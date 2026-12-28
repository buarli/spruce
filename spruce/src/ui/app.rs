use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    actions, anchored, canvas, deferred, div, ease_in_out, ease_out_quint, img, linear_color_stop,
    linear_gradient, point, prelude::*, px, quad, rgba, size, transparent_black, Anchor, AnyElement,
    Animation, AnimationExt as _, Bounds, ClickEvent, ClipboardItem, Context, DispatchPhase, Div, Entity,
    FontWeight, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ObjectFit,
    Pixels, Point, Render, Rgba, Subscription, Window,
};
use serde_json::{json, Value};

use crate::backend::{
    dedupe_tracks, mpris::{MprisCommand, MprisService, MprisState},
    pick_image, Artist, Backend, CacheData, CssFile, DetailData, Device, Image, LocalStatus,
    Playback, Playlist, Profile, QueueData, SearchResults, Track, LIKED_CONTEXT,
};
use crate::ui::icons::{self, Icon};
use crate::ui::input::{InputEvent, TextInput};
use crate::ui::theme::Palette;

actions!(spruce, [TogglePlayPause]);

#[derive(Clone, Debug, PartialEq, Eq)]
enum View {
    Home,
    Search,
    Library,
    Queue,
    Recommendations,
    Artists,
    Detail { kind: String, id: String },
}

#[derive(Clone)]
struct Toast {
    message: String,
    error: bool,
    at: Instant,
}

const VOLUME_SEND_INTERVAL: Duration = Duration::from_millis(250);
const SEEK_SEND_INTERVAL: Duration = Duration::from_millis(250);
const PLAYBACK_POLL_SECS: u64 = 10;
const RATE_LIMIT_POLL_SECS: u64 = 30;
const TICK_INTERVAL_MS: u64 = 500;
const QUEUE_REMOVE_POLL_MS: u64 = 500;
const TRANSPORT_SYNC_ATTEMPTS: u32 = 14;
const TRANSPORT_SYNC_INTERVAL: Duration = Duration::from_millis(160);
const TRANSPORT_SYNC_DEADLINE: Duration = Duration::from_secs(3);

#[derive(Clone)]
struct TrackMenuState {
    track: Track,
    context_uri: Option<String>,
    queue_index: Option<usize>,
    from_recent: bool,
    position: Point<Pixels>,
}

#[derive(Clone)]
struct RemovedQueueItem {
    uri: String,
}

#[derive(Clone)]
struct TransportSync {
    previous_item: Option<(String, String)>,
    previous_progress: u64,
    deadline: Instant,
}

#[derive(Clone, Copy)]
struct VolumeDrag {
    left: Pixels,
    width: Pixels,
    last_request_at: Instant,
    last_requested_volume: u32,
}

#[derive(Clone, Copy)]
struct ProgressDrag {
    left: Pixels,
    width: Pixels,
    last_request_at: Instant,
    last_requested_position: u64,
}

fn volume_from_fraction(fraction: f32) -> u32 {
    (fraction.clamp(0.0, 1.0) * 100.0).round() as u32
}

fn fraction_from_x(left: Pixels, width: Pixels, x: Pixels) -> f32 {
    if width.as_f32() <= 0.0 {
        0.0
    } else {
        ((x - left) / width).clamp(0.0, 1.0)
    }
}

pub struct SpruceApp {
    backend: Arc<Backend>,
    mpris: MprisService,
    palette: Palette,
    auth_logged_in: bool,
    auth_busy: bool,
    auth_error: Option<String>,
    client_id_input: Entity<TextInput>,
    search_input: Entity<TextInput>,
    soloist_key_input: Entity<TextInput>,
    profile: Option<Profile>,
    playlists: Vec<Playlist>,
    recent: Vec<Track>,
    dismissed_recent: HashSet<String>,
    recommended_playlists: Vec<Playlist>,
    favourite_artists: Vec<Artist>,
    queue: QueueData,
    queue_loading: bool,
    queue_epoch: u64,
    playback: Option<Playback>,
    devices: Vec<Device>,
    search_results: SearchResults,
    search_query: String,
    search_loading: bool,
    detail: Option<DetailData>,
    detail_key: Option<String>,
    detail_loading: bool,
    view: View,
    history: Vec<View>,
    history_index: usize,
    home_loading: bool,
    playback_polling: bool,
    playback_epoch: u64,
    /// Playlist/album/collection currently being played, used to pick the next
    /// track when Spotify's queue is empty.
    play_context_uri: Option<String>,
    /// Optimistic play/pause state `(expected_is_playing, settle_until)`.
    /// Connect devices take a moment to confirm the transition, so poll
    /// snapshots that still show the old state are ignored briefly.
    playback_settle: Option<(bool, Instant)>,
    local: LocalStatus,
    themes: Vec<CssFile>,
    snippets: Vec<CssFile>,
    selected_theme: String,
    enabled_snippets: HashSet<String>,
    theme_hashes: Vec<(String, Palette)>,
    preferred_device_id: Option<String>,
    show_recommendations: bool,
    show_favourites: bool,
    drawer_open: bool,
    drawer_seq: u64,
    device_menu_open: bool,
    track_menu: Option<TrackMenuState>,
    removed_queue: Vec<RemovedQueueItem>,
    transport_sync: Option<TransportSync>,
    transport_sync_seq: u64,
    volume: u32,
    last_volume: u32,
    muted: bool,
    volume_drag: Option<VolumeDrag>,
    volume_in_flight: Option<u32>,
    volume_queued: Option<u32>,
    progress_drag: Option<ProgressDrag>,
    seek_in_flight: Option<u64>,
    seek_queued: Option<u64>,
    toast: Option<Toast>,
    toast_seq: u64,
    last_tick: Instant,
    last_progress_save: Instant,
    last_playback_poll: Instant,
    playback_poll_interval_secs: u64,
    playback_restored: bool,
    restore_guard_cancel: Arc<AtomicBool>,
    pairing_notice_shown: bool,
    _subscriptions: Vec<Subscription>,
}

impl SpruceApp {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let weak_app = cx.weak_entity();
        gpui::App::on_action(cx, move |_: &TogglePlayPause, cx| {
            let _ = weak_app.update(cx, |app, cx| {
                if app.auth_logged_in {
                    app.toggle_play_pause(cx);
                }
            });
        });
        let backend = Backend::new();
        let mpris = MprisService::start();
        let auth = backend.auth_status();
        let cache = backend.load_cache();
        let themes = backend.list_css("themes").unwrap_or_default();
        let snippets = backend.list_css("snippets").unwrap_or_default();

        let mut selected_theme = if cache.selected_theme.trim().is_empty() {
            "System24 Spotify".to_string()
        } else {
            cache.selected_theme.clone()
        };
        if !themes.iter().any(|theme| theme.name == selected_theme) {
            selected_theme = themes
                .iter()
                .find(|theme| theme.name == "Default")
                .or_else(|| themes.first())
                .map(|theme| theme.name.clone())
                .unwrap_or_else(|| "Default".to_string());
        }
        let enabled_snippets: HashSet<String> = cache.enabled_snippets.iter().cloned().collect();
        let palette = Self::compute_palette(&themes, &snippets, &selected_theme, &enabled_snippets);

        let client_id_initial = auth.client_id.clone().unwrap_or_default();
        let client_id_input = {
            let p = palette;
            cx.new(|cx| {
                let mut input = TextInput::new("Spotify Client ID", cx);
                input.set_style(p.surface, p.outline, p.text, p.dim, p.accent, p.radius_sm);
                if !client_id_initial.is_empty() {
                    input.set_content(client_id_initial.clone(), cx);
                }
                input
            })
        };
        let search_input = {
            let p = palette;
            cx.new(|cx| {
                let mut input = TextInput::new("Search songs, albums, artists", cx);
                input.set_style(p.surface, p.outline, p.text, p.dim, p.accent, p.radius_sm);
                input.set_leading_icon(Some(Icon::Search));
                input.set_clear_button(true);
                input
            })
        };
        let soloist_key_input = {
            let p = palette;
            cx.new(|cx| {
                let mut input = TextInput::new("Paste your Spotify Soloist key…", cx);
                input.set_style(p.surface, p.outline, p.text, p.dim, p.accent, p.radius_sm);
                input
            })
        };

        let subscription = cx.subscribe(&search_input, |this, _emitter, event: &InputEvent, cx| {
            match event {
                InputEvent::Submit(query) => this.submit_search(query.clone(), cx),
                InputEvent::Cleared => this.clear_search(cx),
            }
        });
        let login_subscription = cx.subscribe(&client_id_input, |this, _emitter, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Submit(_)) {
                this.start_login(cx);
            }
        });
        let key_subscription = cx.subscribe(&soloist_key_input, |this, _emitter, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Submit(_)) {
                this.save_soloist_key(cx);
            }
        });

        let local = backend.local_status();
        let selected_device = cache.preferred_device_id.clone();
        let logged_in = auth.logged_in;
        let theme_hashes = themes
            .iter()
            .map(|theme| (theme.name.clone(), Palette::from_css(&theme.css, &[])))
            .collect();
        let profile = if logged_in { cache.profile.clone() } else { None };
        let playlists = if logged_in { cache.playlists.clone() } else { Vec::new() };
        let dismissed_recent: HashSet<String> = if logged_in {
            cache.dismissed_recent.iter().cloned().collect()
        } else {
            HashSet::new()
        };
        let recent = if logged_in {
            dedupe_tracks(
                cache
                    .recently_played
                    .iter()
                    .filter(|track| !dismissed_recent.contains(&track.key()))
                    .cloned(),
                Some(12),
            )
        } else {
            Vec::new()
        };
        let recommended_playlists = if logged_in {
            cache.recommended_playlists.clone()
        } else {
            Vec::new()
        };
        let favourite_artists = if logged_in {
            cache.favourite_artists.clone()
        } else {
            Vec::new()
        };
        let show_recommendations = cache.show_recommendations;
        let show_favourites = cache.show_favourites;
        let mut playback = if logged_in { cache.playback.clone() } else { None };
        let initial_play_context = playback
            .as_ref()
            .and_then(|pb| pb.context_uri.clone());
        let mut playback_restored = false;
        if let Some(pb) = playback.as_mut() {
            if pb.item.is_some() {
                // Restore the last played track paused at the saved position.
                pb.is_playing = false;
                let duration = pb.item.as_ref().map(|track| track.duration_ms).unwrap_or(0);
                if duration > 0 {
                    pb.progress_ms = pb.progress_ms.min(duration);
                }
                playback_restored = true;
            } else {
                playback = None;
            }
        }
        let volume = playback
            .as_ref()
            .and_then(|pb| pb.device.as_ref())
            .and_then(|device| device.volume_percent)
            .unwrap_or(60);

        let mut app = Self {
            backend: backend.clone(),
            mpris,
            palette,
            auth_logged_in: logged_in,
            auth_busy: false,
            auth_error: None,
            client_id_input,
            search_input,
            soloist_key_input,
            profile,
            playlists,
            recent,
            dismissed_recent,
            recommended_playlists,
            favourite_artists,
            queue: QueueData::default(),
            queue_loading: false,
            queue_epoch: 0,
            playback,
            devices: Vec::new(),
            search_results: SearchResults::default(),
            search_query: String::new(),
            search_loading: false,
            detail: None,
            detail_key: None,
            detail_loading: false,
            view: View::Home,
            history: vec![View::Home],
            history_index: 0,
            home_loading: false,
            playback_polling: false,
            playback_epoch: 0,
            play_context_uri: initial_play_context,
            playback_settle: None,
            local,
            themes,
            snippets,
            selected_theme,
            enabled_snippets,
            theme_hashes,
            preferred_device_id: selected_device,
            show_recommendations,
            show_favourites,
            drawer_open: false,
            drawer_seq: 0,
            device_menu_open: false,
            track_menu: None,
            removed_queue: Vec::new(),
            transport_sync: None,
            transport_sync_seq: 0,
            volume,
            last_volume: if volume > 0 { volume } else { 60 },
            muted: volume == 0,
            volume_drag: None,
            volume_in_flight: None,
            volume_queued: None,
            progress_drag: None,
            seek_in_flight: None,
            seek_queued: None,
            toast: None,
            toast_seq: 0,
            last_tick: Instant::now(),
            last_progress_save: Instant::now(),
            last_playback_poll: Instant::now() - Duration::from_secs(60),
            playback_poll_interval_secs: PLAYBACK_POLL_SECS,
            playback_restored,
            restore_guard_cancel: Arc::new(AtomicBool::new(false)),
            pairing_notice_shown: false,
            _subscriptions: vec![subscription, login_subscription, key_subscription],
        };

        if logged_in {
            app.start_ticker(cx);
            if app.playback_restored {
                // Persist the paused snapshot right away so a crash or SIGTERM
                // before the next tick doesn't leave cache.json marked playing.
                let snapshot = app.cache_snapshot();
                app.backend.save_cache(&snapshot);
                app.start_restore_guard(cx);
            }
            app.refresh_home(cx);
            if let Some(pb) = &app.playback {
                if let Some(device) = &pb.device {
                    if let Some(volume) = device.volume_percent {
                        app.volume = volume;
                        if volume > 0 {
                            app.last_volume = volume;
                            app.muted = false;
                        }
                    }
                }
            }
        } else {
            app.start_ticker(cx);
        }
        app.sync_mpris();
        app.start_mpris_pump(cx);
        app
    }

    fn compute_palette(
        themes: &[CssFile],
        snippets: &[CssFile],
        selected_theme: &str,
        enabled: &HashSet<String>,
    ) -> Palette {
        let theme_css = themes
            .iter()
            .find(|theme| theme.name == selected_theme)
            .map(|theme| theme.css.as_str())
            .unwrap_or("");
        let active: Vec<(String, String)> = snippets
            .iter()
            .filter(|snippet| enabled.contains(&snippet.name))
            .map(|snippet| (snippet.name.clone(), snippet.css.clone()))
            .collect();
        Palette::from_css(theme_css, &active)
    }

    fn spawn_bg<T, F, H>(cx: &mut Context<Self>, work: F, done: H)
    where
        T: Send + 'static,
        F: FnOnce() -> T + Send + 'static,
        H: FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
    {
        let task = cx.background_spawn(async move { work() });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                done(this, result, cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn spawn_bg_silent<T, F>(cx: &mut Context<Self>, work: F)
    where
        T: Send + 'static,
        F: FnOnce() -> T + Send + 'static,
    {
        let task = cx.background_spawn(async move { work() });
        cx.spawn(async move |_this, _cx| {
            let _ = task.await;
        })
        .detach();
    }

    fn start_ticker(&mut self, cx: &mut Context<Self>) {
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

    fn mpris_state(&self) -> MprisState {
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

    fn sync_mpris(&self) {
        self.mpris.update(self.mpris_state());
    }

    fn start_mpris_pump(&mut self, cx: &mut Context<Self>) {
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

    fn process_mpris_commands(&mut self, cx: &mut Context<Self>) {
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

    fn clear_playback_restored(&mut self) {
        self.playback_restored = false;
        self.restore_guard_cancel.store(true, Ordering::Release);
    }

    fn start_restore_guard(&mut self, cx: &mut Context<Self>) {
        let backend = self.backend.clone();
        let cancel = self.restore_guard_cancel.clone();
        Self::spawn_bg(
            cx,
            move || {
                let start_deadline = Instant::now() + Duration::from_secs(15);
                while !backend.local_status().running {
                    if cancel.load(Ordering::Acquire) || Instant::now() >= start_deadline {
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
                    if cancel.load(Ordering::Acquire) {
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
                                if cancel.load(Ordering::Acquire) {
                                    return;
                                }
                                let device_id = playback
                                    .device
                                    .as_ref()
                                    .map(|device| device.id.clone());
                                match backend.pause(device_id.as_deref()) {
                                    Ok(()) => return,
                                    Err(error) if error.contains("rate limiting") => return,
                                    Err(_) => {}
                                }
                            }
                        }
                        Ok(None) => {}
                        Err(error) if error.contains("rate limiting") => return,
                        Err(_) => {}
                    }
                    std::thread::sleep(Duration::from_millis(500));
                }
            },
            |_this, _result, _cx| {},
        );
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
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
                    Self::spawn_bg(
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

    fn set_toast(&mut self, message: impl Into<String>, error: bool) {
        let message = message.into();
        if error && message.contains("rate limiting") {
            if let Some(toast) = &self.toast {
                if toast.error
                    && toast.message.contains("rate limiting")
                    && Instant::now().duration_since(toast.at) < Duration::from_secs(6)
                {
                    return;
                }
            }
        }
        self.toast = Some(Toast {
            message,
            error,
            at: Instant::now(),
        });
        self.toast_seq = self.toast_seq.wrapping_add(1);
    }

    fn auth_status(&mut self, logged_in: bool) {
        self.auth_logged_in = logged_in;
    }

    fn sync_input_styles(&mut self, cx: &mut Context<Self>) {
        let p = self.palette;
        for input in [&self.client_id_input, &self.search_input, &self.soloist_key_input] {
            input.update(cx, |input, _| {
                input.set_style(p.surface, p.outline, p.text, p.dim, p.accent, p.radius_sm);
            });
        }
    }

    fn apply_theme(&mut self, cx: &mut Context<Self>) {
        self.palette = Self::compute_palette(
            &self.themes,
            &self.snippets,
            &self.selected_theme,
            &self.enabled_snippets,
        );
        self.sync_input_styles(cx);
    }

    fn cache_snapshot(&self) -> CacheData {
        CacheData {
            profile: self.profile.clone(),
            playlists: self.playlists.clone(),
            recently_played: self.recent.clone(),
            playback: self.playback.clone(),
            selected_theme: self.selected_theme.clone(),
            enabled_snippets: {
                let mut names: Vec<String> = self.enabled_snippets.iter().cloned().collect();
                names.sort();
                names
            },
            preferred_device_id: self.preferred_device_id.clone(),
            dismissed_recent: {
                let mut keys: Vec<String> = self.dismissed_recent.iter().cloned().collect();
                keys.sort();
                keys
            },
            recommended_playlists: self.recommended_playlists.clone(),
            favourite_artists: self.favourite_artists.clone(),
            show_recommendations: self.show_recommendations,
            show_favourites: self.show_favourites,
        }
    }

    fn toggle_show_recommendations(&mut self, cx: &mut Context<Self>) {
        self.show_recommendations = !self.show_recommendations;
        if !self.show_recommendations && self.view == View::Recommendations {
            self.view = View::Home;
            self.history = vec![View::Home];
            self.history_index = 0;
        }
        self.save_cache(cx);
        cx.notify();
    }

    fn toggle_show_favourites(&mut self, cx: &mut Context<Self>) {
        self.show_favourites = !self.show_favourites;
        if !self.show_favourites && self.view == View::Artists {
            self.view = View::Home;
            self.history = vec![View::Home];
            self.history_index = 0;
        }
        self.save_cache(cx);
        cx.notify();
    }

    fn save_cache(&self, cx: &mut Context<Self>) {
        let cache = self.cache_snapshot();
        let backend = self.backend.clone();
        Self::spawn_bg_silent(cx, move || backend.save_cache(&cache));
    }

    fn start_login(&mut self, cx: &mut Context<Self>) {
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
        Self::spawn_bg(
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
                        this.auth_error = Some(error.clone());
                        this.auth_status(auth.logged_in);
                        this.set_toast(error, true);
                    }
                }
                cx.notify();
            },
        );
    }

    fn sign_out(&mut self, cx: &mut Context<Self>) {
        let backend = self.backend.clone();
        Self::spawn_bg(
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
                this.transport_sync_seq = this.transport_sync_seq.wrapping_add(1);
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

    fn refresh_home(&mut self, cx: &mut Context<Self>) {
        if self.home_loading {
            return;
        }
        self.home_loading = true;
        cx.notify();
        let backend = self.backend.clone();
        Self::spawn_bg(
            cx,
            move || {
                std::thread::scope(|scope| {
                    let home = scope.spawn(|| backend.fetch_home());
                    let devices = scope.spawn(|| backend.devices().unwrap_or_default());
                    (
                        home.join()
                            .unwrap_or_else(|_| Err("Could not load your library.".to_string())),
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
                                Self::spawn_bg(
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

    fn refresh_devices(&mut self, cx: &mut Context<Self>) {
        let backend = self.backend.clone();
        Self::spawn_bg(
            cx,
            move || backend.devices(),
            |this, result, _cx| match result {
                Ok(devices) => this.devices = devices,
                Err(error) => this.set_toast(error, true),
            },
        );
    }

    fn request_playback(&mut self, cx: &mut Context<Self>) {
        if self.playback_polling || !self.auth_logged_in {
            return;
        }
        self.playback_polling = true;
        self.last_playback_poll = Instant::now();
        let epoch = self.playback_epoch;
        let backend = self.backend.clone();
        Self::spawn_bg(
            cx,
            move || backend.playback(),
            move |this, result, cx| {
                this.playback_polling = false;
                if this.playback_epoch != epoch {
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
                    Err(error) if error.contains("rate limiting") => {
                        this.playback_poll_interval_secs = RATE_LIMIT_POLL_SECS;
                    }
                    Err(_) => {
                        this.playback_poll_interval_secs = PLAYBACK_POLL_SECS;
                    }
                }
            },
        );
    }

    fn apply_playback(&mut self, mut playback: Playback, cx: &mut Context<Self>) {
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
            self.transport_sync_seq = self.transport_sync_seq.wrapping_add(1);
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
            self.queue_epoch = self.queue_epoch.wrapping_add(1);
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

    fn clear_search(&mut self, cx: &mut Context<Self>) {
        if self.search_query.is_empty() && !self.search_loading {
            return;
        }
        self.search_query.clear();
        self.search_loading = false;
        self.search_results = SearchResults::default();
        cx.notify();
    }

    fn submit_search(&mut self, query: String, cx: &mut Context<Self>) {
        let query = query.trim().to_string();
        if query.is_empty() {
            return;
        }
        self.search_query = query.clone();
        self.search_loading = true;
        self.search_results = SearchResults::default();
        self.navigate(View::Search, cx);
        cx.notify();
        let backend = self.backend.clone();
        let for_task = query.clone();
        Self::spawn_bg(
            cx,
            move || backend.search(&for_task),
            move |this, result, cx| {
                if this.search_query != query {
                    return;
                }
                this.search_loading = false;
                match result {
                    Ok(results) => this.search_results = results,
                    Err(error) => this.set_toast(error, true),
                }
                cx.notify();
            },
        );
    }

    fn navigate(&mut self, view: View, cx: &mut Context<Self>) {
        if self.view == view {
            if let View::Detail { kind, id } = view {
                if self.detail_key.as_deref() != Some(&format!("{kind}:{id}")) {
                    self.load_detail(kind, id, cx);
                }
            }
            return;
        }
        if self.history_index + 1 < self.history.len() {
            self.history.truncate(self.history_index + 1);
        }
        self.history.push(view.clone());
        self.history_index = self.history.len() - 1;
        self.view = view;
        self.device_menu_open = false;
        self.track_menu = None;
        if let View::Detail { kind, id } = self.current_view() {
            self.load_detail(kind, id, cx);
        } else if self.view == View::Queue {
            self.refresh_queue(cx);
        }
        cx.notify();
    }

    fn current_view(&self) -> View {
        self.view.clone()
    }

    fn go_back(&mut self, cx: &mut Context<Self>) {
        if self.history_index == 0 {
            return;
        }
        self.history_index -= 1;
        self.view = self.history[self.history_index].clone();
        self.device_menu_open = false;
        self.track_menu = None;
        if let View::Detail { kind, id } = self.current_view() {
            self.load_detail(kind, id, cx);
        } else if self.view == View::Queue {
            self.refresh_queue(cx);
        }
        cx.notify();
    }

    fn go_forward(&mut self, cx: &mut Context<Self>) {
        if self.history_index + 1 >= self.history.len() {
            return;
        }
        self.history_index += 1;
        self.view = self.history[self.history_index].clone();
        self.device_menu_open = false;
        self.track_menu = None;
        if let View::Detail { kind, id } = self.current_view() {
            self.load_detail(kind, id, cx);
        } else if self.view == View::Queue {
            self.refresh_queue(cx);
        }
        cx.notify();
    }

    fn open_detail(&mut self, kind: impl Into<String>, id: impl Into<String>, cx: &mut Context<Self>) {
        let kind = kind.into();
        let id = id.into();
        self.navigate(View::Detail { kind, id }, cx);
    }

    fn load_detail(&mut self, kind: String, id: String, cx: &mut Context<Self>) {
        let key = format!("{kind}:{id}");
        if self.detail_key.as_deref() == Some(&key) && (self.detail.is_some() || self.detail_loading) {
            return;
        }
        self.detail_key = Some(key.clone());
        self.detail = None;
        self.detail_loading = true;
        cx.notify();
        let backend = self.backend.clone();
        let for_task_kind = kind.clone();
        let for_task_id = id.clone();
        Self::spawn_bg(
            cx,
            move || backend.detail(&for_task_kind, (!for_task_id.is_empty()).then_some(for_task_id.as_str())),
            move |this, result, cx| {
                if this.detail_key.as_deref() != Some(&key) {
                    return;
                }
                this.detail_loading = false;
                match result {
                    Ok(detail) => this.detail = Some(detail),
                    Err(error) => this.set_toast(error, true),
                }
                cx.notify();
            },
        );
    }

    fn preferred_and_active(&self) -> (Option<String>, Option<String>) {
        let active = self
            .playback
            .as_ref()
            .and_then(|pb| pb.device.as_ref())
            .map(|device| device.id.clone());
        (self.preferred_device_id.clone(), active)
    }

    fn optimistic_play(&mut self, track: Option<Track>, cx: &mut Context<Self>) {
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

    fn play_body(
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
        self.queue_epoch = self.queue_epoch.wrapping_add(1);
        self.queue.queue.clear();
        self.queue.currently_playing = None;
        self.cancel_transport_sync();
        self.playback_epoch = self.playback_epoch.wrapping_add(1);
        let action_epoch = self.playback_epoch;
        self.track_menu = None;
        self.optimistic_play(optimistic_track, cx);
        Self::spawn_bg(
            cx,
            move || backend.play(preferred.as_deref(), active.as_deref(), body),
            move |this, result, cx| {
                if this.playback_epoch != action_epoch {
                    return;
                }
                let succeeded = result.is_ok();
                if let Err(error) = result {
                    this.set_toast(error, true);
                    this.playback = previous_playback;
                    this.play_context_uri = previous_context;
                    this.playback_epoch = this.playback_epoch.wrapping_add(1);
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

    fn play_track(&mut self, track: Track, context_uri: Option<String>, cx: &mut Context<Self>) {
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

    fn play_detail(&mut self, cx: &mut Context<Self>) {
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

    fn play_recent(&mut self, cx: &mut Context<Self>) {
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

    fn retain_visible_recent(&mut self) {
        let dismissed = self.dismissed_recent.clone();
        self.recent = dedupe_tracks(
            self.recent
                .drain(..)
                .filter(|track| !dismissed.contains(&track.key())),
            Some(12),
        );
    }

    fn remove_recent_track(&mut self, track: Track, cx: &mut Context<Self>) {
        let key = track.key();
        let name = track.name.clone();
        self.dismissed_recent.insert(key.clone());
        self.recent.retain(|item| item.key() != key);
        self.save_cache(cx);
        self.set_toast(format!("Removed “{name}” from Jump back in"), false);
        cx.notify();
    }

    fn clear_recent(&mut self, cx: &mut Context<Self>) {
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

    fn queue_track(&mut self, track: Track, cx: &mut Context<Self>) {
        if track.uri.is_empty() {
            self.set_toast("This track cannot be queued.", true);
            cx.notify();
            return;
        }
        let uri = track.uri.clone();
        let name = track.name.clone();
        let backend = self.backend.clone();
        Self::spawn_bg(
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

    fn refresh_queue(&mut self, cx: &mut Context<Self>) {
        if !self.auth_logged_in {
            return;
        }
        if self.queue_loading {
            // Invalidate the in-flight request; it will re-request when done.
            self.queue_epoch = self.queue_epoch.wrapping_add(1);
            return;
        }
        self.queue_loading = true;
        let epoch = self.queue_epoch;
        cx.notify();
        let backend = self.backend.clone();
        Self::spawn_bg(
            cx,
            move || backend.queue(),
            move |this, result, cx| {
                this.queue_loading = false;
                if this.queue_epoch != epoch {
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

    fn filter_removed_queue(&mut self, mut tracks: Vec<Track>) -> Vec<Track> {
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

    fn remove_from_queue(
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

    fn skip_removed_track(&mut self, cx: &mut Context<Self>) {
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
        self.playback_epoch = self.playback_epoch.wrapping_add(1);
        let action_epoch = self.playback_epoch;
        self.sync_mpris();
        self.start_transport_sync(previous_item, previous_progress, cx);
        let context_hint = self.play_context_uri.clone().or_else(|| {
            self.playback
                .as_ref()
                .and_then(|playback| playback.context_uri.clone())
        });
        let backend = self.backend.clone();
        Self::spawn_bg(
            cx,
            move || backend.next(context_hint.as_deref()),
            move |this, result, cx| {
                if this.playback_epoch != action_epoch {
                    return;
                }
                match result {
                    Ok(()) => {
                        this.last_playback_poll = Instant::now() - Duration::from_secs(60);
                        this.request_playback(cx);
                    }
                    Err(error) => {
                        if !error.contains("Restriction violated") {
                            this.set_toast(error, true);
                        }
                        this.cancel_transport_sync();
                        this.playback_epoch = this.playback_epoch.wrapping_add(1);
                        this.last_playback_poll = Instant::now() - Duration::from_secs(60);
                        this.request_playback(cx);
                    }
                }
                cx.notify();
            },
        );
    }

    fn cancel_transport_sync(&mut self) {
        self.transport_sync = None;
        self.transport_sync_seq = self.transport_sync_seq.wrapping_add(1);
    }

    fn start_transport_sync(
        &mut self,
        previous_item: Option<(String, String)>,
        previous_progress: u64,
        cx: &mut Context<Self>,
    ) {
        self.transport_sync_seq = self.transport_sync_seq.wrapping_add(1);
        let seq = self.transport_sync_seq;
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
                        if this.transport_sync_seq != seq || this.transport_sync.is_none() {
                            return false;
                        }
                        let expired = this
                            .transport_sync
                            .as_ref()
                            .is_some_and(|sync| Instant::now() >= sync.deadline);
                        if expired {
                            this.transport_sync = None;
                            this.transport_sync_seq = this.transport_sync_seq.wrapping_add(1);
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
                if this.transport_sync_seq == seq && this.transport_sync.is_some() {
                    this.transport_sync = None;
                    this.transport_sync_seq = this.transport_sync_seq.wrapping_add(1);
                    this.last_playback_poll = Instant::now() - Duration::from_secs(60);
                    this.request_playback(cx);
                }
            });
        })
        .detach();
    }

    fn refresh_queue_soon(&mut self, delay: Duration, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let _ = this.update(cx, |this, cx| {
                this.queue_loading = false;
                this.refresh_queue(cx);
            });
        })
        .detach();
    }

    fn start_fast_playback_polls(&mut self, cx: &mut Context<Self>) {
        self.transport_sync_seq = self.transport_sync_seq.wrapping_add(1);
        let seq = self.transport_sync_seq;
        cx.spawn(async move |this, cx| {
            for _ in 0..TRANSPORT_SYNC_ATTEMPTS {
                cx.background_executor()
                    .timer(TRANSPORT_SYNC_INTERVAL)
                    .await;
                let alive = this
                    .update(cx, |this, cx| {
                        if this.transport_sync_seq != seq {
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

    fn toggle_play_pause(&mut self, cx: &mut Context<Self>) {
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
            self.playback_epoch = self.playback_epoch.wrapping_add(1);
            let action_epoch = self.playback_epoch;
            self.playback_settle = Some((false, Instant::now() + Duration::from_millis(1500)));
            if let Some(pb) = self.playback.as_mut() {
                pb.is_playing = false;
            }
            self.save_cache(cx);
            self.sync_mpris();
            cx.notify();
            Self::spawn_bg(
                cx,
                move || backend.pause(device_id.as_deref()),
                move |this, result, cx| {
                    if this.playback_epoch != action_epoch {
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
            self.playback_epoch = self.playback_epoch.wrapping_add(1);
            let action_epoch = self.playback_epoch;
            self.playback_settle = Some((true, Instant::now() + Duration::from_millis(1500)));
            if let Some(pb) = self.playback.as_mut() {
                pb.is_playing = true;
            }
            self.save_cache(cx);
            self.sync_mpris();
            cx.notify();
            let (preferred, active) = self.preferred_and_active();
            let volume = self.volume;
            Self::spawn_bg(
                cx,
                move || {
                    let result = backend.play(preferred.as_deref(), active.as_deref(), body);
                    if result.is_ok() && restored {
                        let _ = backend.set_volume(volume);
                    }
                    result
                },
                move |this, result, cx| {
                    if this.playback_epoch != action_epoch {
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

    fn playback_command<F>(&mut self, cx: &mut Context<Self>, command: F)
    where
        F: FnOnce(&Backend) -> Result<(), String> + Send + 'static,
    {
        self.clear_playback_restored();
        let backend = self.backend.clone();
        Self::spawn_bg(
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

    fn next_track(&mut self, cx: &mut Context<Self>) {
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
        self.queue_epoch = self.queue_epoch.wrapping_add(1);
        self.clear_playback_restored();
        self.cancel_transport_sync();
        self.playback_epoch = self.playback_epoch.wrapping_add(1);
        let action_epoch = self.playback_epoch;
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
        Self::spawn_bg(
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
                if this.playback_epoch != action_epoch {
                    return;
                }
                match result {
                    Ok(()) => {
                        this.last_playback_poll = Instant::now() - Duration::from_secs(60);
                        this.request_playback(cx);
                        this.refresh_queue_soon(Duration::from_millis(450), cx);
                    }
                    Err(error) => {
                        if !error.contains("Restriction violated") {
                            this.set_toast(error, true);
                        }
                        this.cancel_transport_sync();
                        this.playback_epoch = this.playback_epoch.wrapping_add(1);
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

    fn previous_track(&mut self, cx: &mut Context<Self>) {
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
        self.playback_epoch = self.playback_epoch.wrapping_add(1);
        let action_epoch = self.playback_epoch;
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
        Self::spawn_bg(
            cx,
            move || backend.previous(),
            move |this, result, cx| {
                if this.playback_epoch != action_epoch {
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
                        this.playback_epoch = this.playback_epoch.wrapping_add(1);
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

    fn toggle_shuffle(&mut self, cx: &mut Context<Self>) {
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

    fn cycle_repeat(&mut self, cx: &mut Context<Self>) {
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

    fn playback_duration(&self) -> u64 {
        self.playback
            .as_ref()
            .and_then(|pb| pb.item.as_ref())
            .map(|track| track.duration_ms)
            .unwrap_or(0)
    }

    fn position_from_fraction(&self, fraction: f32) -> Option<u64> {
        let duration = self.playback_duration();
        if duration == 0 {
            return None;
        }
        Some(((duration as f64) * (fraction.clamp(0.0, 1.0) as f64)) as u64)
    }

    fn apply_progress_local(&mut self, position: u64, cx: &mut Context<Self>) {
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

    fn send_seek(&mut self, position: u64, cx: &mut Context<Self>) {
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

    fn start_seek_request(&mut self, position: u64, cx: &mut Context<Self>) {
        self.seek_in_flight = Some(position);
        let backend = self.backend.clone();
        Self::spawn_bg(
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

    fn begin_progress_drag(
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

    fn update_progress_drag(&mut self, fraction: f32, cx: &mut Context<Self>) {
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

    fn finish_progress_drag(&mut self, fraction: Option<f32>, cx: &mut Context<Self>) {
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

    fn apply_volume_local(&mut self, volume: u32, cx: &mut Context<Self>) {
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

    fn send_volume(&mut self, volume: u32, cx: &mut Context<Self>) {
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

    fn start_volume_request(&mut self, volume: u32, cx: &mut Context<Self>) {
        let volume = volume.min(100);
        self.volume_in_flight = Some(volume);
        let backend = self.backend.clone();
        Self::spawn_bg(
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

    fn set_volume(&mut self, volume: u32, cx: &mut Context<Self>) {
        let volume = volume.min(100);
        self.apply_volume_local(volume, cx);
        self.send_volume(volume, cx);
    }

    fn begin_volume_drag(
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

    fn update_volume_drag(&mut self, fraction: f32, cx: &mut Context<Self>) {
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

    fn finish_volume_drag(&mut self, fraction: Option<f32>, cx: &mut Context<Self>) {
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

    fn toggle_mute(&mut self, cx: &mut Context<Self>) {
        if self.muted || self.volume == 0 {
            let restore = self.last_volume.max(1);
            self.set_volume(restore, cx);
        } else {
            self.set_volume(0, cx);
        }
    }

    fn select_device(&mut self, device: Device, cx: &mut Context<Self>) {
        self.device_menu_open = false;
        self.track_menu = None;
        self.cancel_transport_sync();
        self.preferred_device_id = Some(device.id.clone());
        self.save_cache(cx);
        self.set_toast(format!("Switched to {}", device.name), false);
        cx.notify();
        let backend = self.backend.clone();
        let device_id = device.id.clone();
        Self::spawn_bg(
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

    fn select_theme(&mut self, name: String, cx: &mut Context<Self>) {
        if self.selected_theme == name {
            return;
        }
        self.selected_theme = name;
        self.apply_theme(cx);
        self.save_cache(cx);
        self.set_toast(format!("Theme: {}", self.selected_theme), false);
        cx.notify();
    }

    fn toggle_snippet(&mut self, name: String, cx: &mut Context<Self>) {
        if self.enabled_snippets.contains(&name) {
            self.enabled_snippets.remove(&name);
        } else {
            self.enabled_snippets.insert(name);
        }
        self.apply_theme(cx);
        self.save_cache(cx);
        cx.notify();
    }

    fn reload_css(&mut self, cx: &mut Context<Self>) {
        let backend = self.backend.clone();
        Self::spawn_bg(
            cx,
            move || (backend.list_css("themes"), backend.list_css("snippets")),
            |this, result, cx| {
                match result {
                    (Ok(themes), Ok(snippets)) => {
                        this.themes = themes;
                        this.snippets = snippets;
                        if !this.themes.iter().any(|theme| theme.name == this.selected_theme) {
                            this.selected_theme = this
                                .themes
                                .iter()
                                .find(|theme| theme.name == "Default")
                                .or_else(|| this.themes.first())
                                .map(|theme| theme.name.clone())
                                .unwrap_or_else(|| "Default".to_string());
                        }
                        let snippets = &this.snippets;
                        this.enabled_snippets
                            .retain(|name| snippets.iter().any(|snippet| &snippet.name == name));
                        this.theme_hashes = this
                            .themes
                            .iter()
                            .map(|theme| (theme.name.clone(), Palette::from_css(&theme.css, &[])))
                            .collect();
                        this.apply_theme(cx);
                        this.set_toast("Reloaded CSS files from disk.", false);
                    }
                    (Err(error), _) | (_, Err(error)) => this.set_toast(error, true),
                }
                cx.notify();
            },
        );
    }

    fn open_css_folder(&mut self, kind: &'static str, cx: &mut Context<Self>) {
        let backend = self.backend.clone();
        Self::spawn_bg(
            cx,
            move || backend.open_css_folder(kind),
            |this, result, cx| {
                if let Err(error) = result {
                    this.set_toast(error, true);
                }
                cx.notify();
            },
        );
    }

    fn save_soloist_key(&mut self, cx: &mut Context<Self>) {
        let key = self.soloist_key_input.read(cx).content().trim().to_string();
        if key.is_empty() {
            self.set_toast("Paste your Spotify Soloist key first.", true);
            cx.notify();
            return;
        }
        self.soloist_key_input.update(cx, |input, cx| input.clear(cx));
        let backend = self.backend.clone();
        Self::spawn_bg(
            cx,
            move || backend.set_soloist_key(&key),
            |this, result, cx| {
                match result {
                    Ok(()) => {
                        this.set_toast("Soloist key saved. Restarting local playback…", false);
                        this.local = this.backend.local_status();
                    }
                    Err(error) => this.set_toast(error, true),
                }
                cx.notify();
            },
        );
    }

    fn start_local(&mut self, cx: &mut Context<Self>) {
        self.backend.local.start();
        self.set_toast("Starting local playback…", false);
        cx.notify();
    }

    fn effective_devices(&self) -> Vec<Device> {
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

    fn open_drawer(&mut self, cx: &mut Context<Self>) {
        self.drawer_open = true;
        self.drawer_seq = self.drawer_seq.wrapping_add(1);
        self.device_menu_open = false;
        self.track_menu = None;
        cx.notify();
    }

    fn close_drawer(&mut self, cx: &mut Context<Self>) {
        self.drawer_open = false;
        cx.notify();
    }

    fn login_view(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let redirect = crate::backend::core::REDIRECT_URI;
        let busy = self.auth_busy;
        let error = self.auth_error.clone();

        let mut card = div()
            .w(px(520.))
            .p(px(32.))
            .rounded(px(p.radius))
            .bg(p.panel)
            .border_1()
            .border_color(p.outline)
            .shadow_lg()
            .flex()
            .flex_col()
            .gap(px(18.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        div()
                            .size(px(44.))
                            .rounded(px(p.radius_sm))
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(p.accent)
                            .text_color(p.on_accent)
                            .text_size(px(24.))
                            .font_weight(FontWeight::BOLD)
                            .child("S"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(24.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("Spruce"),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(p.dim)
                                    .child("A native Spotify client in Rust + GPUI"),
                            ),
                    ),
            )
            .child(
                div()
                    .text_size(px(20.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Connect your Spotify account"),
            )
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(p.secondary)
                    .line_height(px(20.))
                    .child(
                        "Sign in with your own Spotify Developer app using OAuth PKCE. \
                         Save the redirect URI below in your Spotify app settings first.",
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_size(px(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.dim)
                            .child("SPOTIFY CLIENT ID"),
                    )
                    .child(self.client_id_input.clone()),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(10.))
                    .p(px(10.))
                    .rounded(px(p.radius_sm))
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.outline)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(px(10.))
                                    .text_color(p.dim)
                                    .child("REDIRECT URI"),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .font_family("JetBrains Mono")
                                    .child(redirect.to_string()),
                            ),
                    )
                    .child(
                        div()
                            .id("copy-redirect")
                            .px(px(10.))
                            .py(px(6.))
                            .rounded(px(p.radius_sm))
                            .bg(p.surface_hover)
                            .hover(|style| style.bg(p.surface_active))
                            .cursor_pointer()
                            .text_size(px(12.))
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                    crate::backend::core::REDIRECT_URI.to_string(),
                                ));
                                this.set_toast("Redirect URI copied.", false);
                                cx.notify();
                            }))
                            .child("Copy"),
                    ),
            );

        if let Some(error) = error {
            card = card.child(
                div()
                    .p(px(12.))
                    .rounded(px(p.radius_sm))
                    .bg(p.danger.opacity(0.12))
                    .border_1()
                    .border_color(p.danger.opacity(0.45))
                    .text_color(p.danger)
                    .text_size(px(12.))
                    .child(error),
            );
        }

        let button_label = if busy {
            "Waiting for Spotify in your browser…"
        } else {
            "Sign in with Spotify"
        };
        card = card.child(
            div()
                .id("login-button")
                .w_full()
                .h(px(44.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(p.radius_sm))
                .bg(if busy { p.surface_active } else { p.accent })
                .hover(|style| style.bg(p.accent_hover))
                .cursor_pointer()
                .text_color(p.on_accent)
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(14.))
                .when(busy, |el| {
                    el.child(
                        div()
                            .text_size(px(13.))
                            .with_animation(
                                "login-pulse",
                                Animation::new(Duration::from_millis(700))
                                    .repeat()
                                    .with_max_fps(30.0)
                                    .with_easing(ease_in_out),
                                |el, delta| el.opacity(0.55 + 0.45 * delta),
                            )
                            .child(button_label),
                    )
                })
                .when(!busy, |el| el.child(button_label))
                .on_click(cx.listener(|this, _, _, cx| this.start_login(cx))),
        );

        card = card.child(
            div()
                .text_size(px(11.5))
                .text_color(p.dim)
                .line_height(px(17.))
                .child(
                    "Soloist local playback starts automatically after sign-in. \
                     If you already signed in before, Spruce resumes from your saved session.",
                ),
        );

        div()
            .size_full()
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .bg(p.bg)
            .child(
                div()
                    .absolute()
                    .top(px(120.))
                    .left(px(120.))
                    .size(px(360.))
                    .rounded_full()
                    .bg(p.accent.opacity(0.07)),
            )
            .child(
                div()
                    .absolute()
                    .bottom(px(100.))
                    .right(px(140.))
                    .size(px(420.))
                    .rounded_full()
                    .bg(p.surface_hover.opacity(0.35)),
            )
            .child(
                card.with_animation(
                    "login-card-in",
                    Animation::new(Duration::from_millis(420))
                        .with_max_fps(60.0)
                        .with_easing(ease_out_quint()),
                    |el, delta| el.opacity(delta),
                ),
            )
            .into_any_element()
    }

    fn sidebar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let profile_name = self
            .profile
            .as_ref()
            .map(|profile| profile.name().to_string())
            .unwrap_or_else(|| "Spotify".to_string());
        let local = &self.local;
        let local_color = if local.running {
            p.accent
        } else if local.pairing {
            p.warning
        } else if local.error.is_some() {
            p.danger
        } else {
            p.dim
        };
        let local_text = if local.running {
            "Local playback ready".to_string()
        } else if local.pairing {
            "Pair Spruce in Spotify".to_string()
        } else if local.starting {
            "Starting local playback…".to_string()
        } else if let Some(error) = &local.error {
            error.clone()
        } else {
            "Local playback offline".to_string()
        };

        let nav_item = |id: &'static str,
                        label: &'static str,
                        icon: Icon,
                        active: bool,
                        this_cx: &mut Context<Self>,
                        action: fn(&mut SpruceApp, &mut Context<SpruceApp>)| {
            let bg = if active {
                p.surface
            } else {
                p.panel.opacity(0.0)
            };
            div()
                .id(id)
                .w_full()
                .flex()
                .items_center()
                .gap(px(11.))
                .px(px(12.))
                .py(px(9.))
                .rounded(px(p.radius_sm))
                .bg(bg)
                .border_1()
                .border_color(if active { p.outline } else { rgba(0x00000000) })
                .when(!active, |el| el.hover(|style| style.bg(p.surface_hover)))
                .cursor_pointer()
                .text_size(px(13.))
                .font_weight(if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .text_color(if active { p.text } else { p.secondary })
                .on_click(this_cx.listener(move |this, _, _, cx| action(this, cx)))
                .child(
                    div()
                        .size(px(18.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icons::icon(
                            icon,
                            16.0,
                            if active { p.accent } else { p.dim },
                        )),
                )
                .child(label)
        };

        let nav_home = nav_item("nav-home", "Home", Icon::Home, self.view == View::Home, cx, |this, cx| {
            this.navigate(View::Home, cx);
        });
        let nav_search = nav_item(
            "nav-search",
            "Search",
            Icon::Search,
            self.view == View::Search,
            cx,
            |this, cx| {
                this.navigate(View::Search, cx);
            },
        );
        let nav_library = nav_item(
            "nav-library",
            "Library",
            Icon::Library,
            self.view == View::Library,
            cx,
            |this, cx| {
                this.navigate(View::Library, cx);
            },
        );
        let liked_active = matches!(
            &self.view,
            View::Detail { kind, .. } if kind == "liked"
        );
        let nav_queue = nav_item(
            "nav-queue",
            "Queue",
            Icon::ListMusic,
            self.view == View::Queue,
            cx,
            |this, cx| {
                this.navigate(View::Queue, cx);
            },
        );
        let nav_liked = nav_item(
            "nav-liked",
            "Liked Songs",
            if liked_active {
                Icon::HeartFilled
            } else {
                Icon::Heart
            },
            liked_active,
            cx,
            |this, cx| {
                this.open_detail("liked", "", cx);
            },
        );
        let nav_recommendations = self.show_recommendations.then(|| {
            nav_item(
                "nav-recommendations",
                "Recommended",
                Icon::Sparkles,
                self.view == View::Recommendations,
                cx,
                |this, cx| {
                    this.navigate(View::Recommendations, cx);
                },
            )
        });
        let nav_artists = self.show_favourites.then(|| {
            nav_item(
                "nav-artists",
                "Favourite artists",
                Icon::Star,
                self.view == View::Artists,
                cx,
                |this, cx| {
                    this.navigate(View::Artists, cx);
                },
            )
        });

        let playlists = &self.playlists;
        let current_detail = match &self.view {
            View::Detail { kind, id } if kind == "playlist" => Some(id.clone()),
            _ => None,
        };
        let playlist_rows: Vec<AnyElement> = playlists
            .iter()
            .map(|playlist| {
                let active = current_detail.as_deref() == Some(playlist.id.as_str());
                let id_for_click = playlist.id.clone();
                div()
                    .id(format!("side-playlist-{}", playlist.id))
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(8.))
                    .py(px(6.))
                    .rounded(px(p.radius_sm))
                    .bg(if active { p.surface } else { p.panel })
                    .border_1()
                    .border_color(if active { p.outline } else { rgba(0x00000000) })
                    .hover(|style| style.bg(p.surface_hover))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open_detail("playlist", id_for_click.clone(), cx);
                    }))
                    .child(cover_images(&playlist.images, 1, &playlist.name, 30.0, p))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(if active {
                                        FontWeight::MEDIUM
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .text_color(if active { p.text } else { p.secondary })
                                    .text_ellipsis()
                                    .child(playlist.name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(p.dim)
                                    .text_ellipsis()
                                    .child(format!("{} tracks", playlist.total_tracks)),
                            ),
                    )
                    .into_any_element()
            })
            .collect();

        let mut list = div()
            .id("sidebar-playlists")
            .flex()
            .flex_col()
            .gap(px(2.))
            .flex_1()
            .overflow_y_scroll()
            .children(playlist_rows);
        if self.playlists.is_empty() {
            list = list.child(
                div()
                    .px(px(8.))
                    .py(px(6.))
                    .text_size(px(12.))
                    .text_color(p.dim)
                    .child("Your playlists will appear here."),
            );
        }

        div()
            .w(px(if self.palette.compact { 206. } else { 236. }))
            .h_full()
            .flex()
            .flex_col()
            .gap(px(4.))
            .p(px(12.))
            .bg(p.panel)
            .border_r_1()
            .border_color(p.outline)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(8.))
                    .pb(px(10.))
                    .pt(px(4.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(9.))
                            .child(
                                div()
                                    .size(px(26.))
                                    .rounded(px(p.radius_sm))
                                    .bg(linear_gradient(
                                        135.,
                                        linear_color_stop(p.accent, 0.0),
                                        linear_color_stop(p.accent_hover, 1.0),
                                    ))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_color(p.on_accent)
                                    .font_weight(FontWeight::BOLD)
                                    .text_size(px(15.))
                                    .child("S"),
                            )
                            .child(
                                div()
                                    .text_size(px(18.))
                                    .font_weight(FontWeight::BOLD)
                                    .child("Spruce"),
                            ),
                    )
                    .child(
                        div()
                            .px(px(6.))
                            .py(px(2.))
                            .rounded(px(p.radius_sm))
                            .bg(p.surface)
                            .text_size(px(9.))
                            .text_color(p.dim)
                            .child("GPUI"),
                    ),
            )
            .child(nav_home)
            .child(nav_search)
            .child(nav_library)
            .child(nav_queue)
            .child(nav_liked)
            .when_some(nav_recommendations, |el, item| el.child(item))
            .when_some(nav_artists, |el, item| el.child(item))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(8.))
                    .pt(px(14.))
                    .pb(px(4.))
                    .child(
                        div()
                            .text_size(px(10.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.dim)
                            .child("PLAYLISTS"),
                    )
                    .child(
                        div()
                            .text_size(px(10.))
                            .text_color(p.dim)
                            .child(format!("{}", self.playlists.len())),
                    ),
            )
            .child(list)
            .child(
                div()
                    .id("sidebar-local")
                    .w_full()
                    .p(px(10.))
                    .rounded(px(p.radius_sm))
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.outline)
                    .hover(|style| style.bg(p.surface_hover))
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| this.open_drawer(cx)))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(div().size(px(8.)).rounded_full().bg(local_color))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .text_size(px(11.))
                                    .text_color(if local.error.is_some() {
                                        p.danger
                                    } else {
                                        p.secondary
                                    })
                                    .text_ellipsis()
                                    .child(local_text),
                            )
                            .child(
                                div()
                                    .text_size(px(10.))
                                    .text_color(p.dim)
                                    .child("Settings"),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(6.))
                    .pt(px(2.))
                    .child(
                        div()
                            .size(px(24.))
                            .rounded_full()
                            .bg(p.accent.opacity(0.25))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(10.))
                            .text_color(p.accent)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(
                                profile_name
                                    .chars()
                                    .next()
                                    .unwrap_or('S')
                                    .to_uppercase()
                                    .to_string(),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(11.5))
                            .text_color(p.secondary)
                            .text_ellipsis()
                            .child(profile_name),
                    ),
            )
            .into_any_element()
    }

    fn topbar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let can_back = self.history_index > 0;
        let can_forward = self.history_index + 1 < self.history.len();
        let profile_name = self
            .profile
            .as_ref()
            .map(|profile| profile.name().to_string())
            .unwrap_or_else(|| "Spotify".to_string());
        let refreshing =
            self.home_loading || self.search_loading || self.detail_loading || self.queue_loading;

        div()
            .h(px(64.))
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(20.))
            .bg(p.bg_elevated)
            .border_b_1()
            .border_color(p.outline)
            .flex_none()
            .child(
                div()
                    .id("nav-back")
                    .size(px(34.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(p.radius_sm))
                    .bg(p.panel)
                    .border_1()
                    .border_color(p.outline)
                    .cursor_pointer()
                    .when(can_back, |el| el.hover(|style| style.bg(p.surface_hover)))
                    .opacity(if can_back { 1.0 } else { 0.35 })
                    .child(icons::icon(
                        Icon::ChevronLeft,
                        17.0,
                        if can_back { p.secondary } else { p.dim },
                    ))
                    .on_click(cx.listener(|this, _, _, cx| this.go_back(cx))),
            )
            .child(
                div()
                    .id("nav-forward")
                    .size(px(34.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(p.radius_sm))
                    .bg(p.panel)
                    .border_1()
                    .border_color(p.outline)
                    .cursor_pointer()
                    .when(can_forward, |el| el.hover(|style| style.bg(p.surface_hover)))
                    .opacity(if can_forward { 1.0 } else { 0.35 })
                    .child(icons::icon(
                        Icon::ChevronRight,
                        17.0,
                        if can_forward { p.secondary } else { p.dim },
                    ))
                    .on_click(cx.listener(|this, _, _, cx| this.go_forward(cx))),
            )
            .child(
                div()
                    .flex_1()
                    .max_w(px(560.))
                    .min_w(px(0.))
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .child(self.search_input.clone()),
                    ),
            )
            .child(
                div()
                    .id("refresh-button")
                    .h(px(34.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .rounded(px(p.radius_sm))
                    .bg(p.panel)
                    .border_1()
                    .border_color(p.outline)
                    .hover(|style| style.bg(p.surface_hover))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .text_color(p.secondary)
                    .child(icons::icon(
                        Icon::Refresh,
                        14.0,
                        if refreshing { p.accent } else { p.secondary },
                    ))
                    .child("Refresh")
                    .on_click(cx.listener(|this, _, _, cx| this.refresh_home(cx))),
            )
            .child(
                div()
                    .id("themes-button")
                    .h(px(34.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .rounded(px(p.radius_sm))
                    .bg(p.panel)
                    .border_1()
                    .border_color(p.outline)
                    .hover(|style| style.bg(p.surface_hover))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .text_color(p.secondary)
                    .child(icons::icon(Icon::Settings, 14.0, p.secondary))
                    .child("Settings")
                    .on_click(cx.listener(|this, _, _, cx| this.open_drawer(cx))),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .pl(px(6.))
                    .child(
                        div()
                            .size(px(30.))
                            .rounded_full()
                            .bg(p.accent.opacity(0.22))
                            .border_1()
                            .border_color(p.accent.opacity(0.5))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.accent)
                            .child(
                                profile_name
                                    .chars()
                                    .next()
                                    .unwrap_or('S')
                                    .to_uppercase()
                                    .to_string(),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(profile_name),
                            )
                            .child(
                                div()
                                    .text_size(px(10.))
                                    .text_color(p.dim)
                                    .child("Spotify"),
                            ),
                    )
                    .child(
                        div()
                            .id("top-signout")
                            .h(px(30.))
                            .px(px(10.))
                            .flex()
                            .items_center()
                            .rounded(px(p.radius_sm))
                            .bg(p.panel)
                            .border_1()
                            .border_color(p.outline)
                            .hover(|style| style.bg(p.surface_hover))
                            .cursor_pointer()
                            .text_size(px(11.))
                            .text_color(p.secondary)
                            .child("Sign out")
                            .on_click(cx.listener(|this, _, _, cx| this.sign_out(cx))),
                    ),
            )
            .into_any_element()
    }

    fn section_title(&self, title: &str) -> AnyElement {
        let p = self.palette;
        div()
            .text_size(px(16.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(p.text)
            .child(title.to_string())
            .into_any_element()
    }

    fn section_header(&self, title: &str, subtitle: &str) -> AnyElement {
        let p = self.palette;
        div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(
                div()
                    .text_size(px(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.text)
                    .child(title.to_string()),
            )
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(p.dim)
                    .child(subtitle.to_string()),
            )
            .into_any_element()
    }

    fn empty_panel(&self, icon: Icon, title: &str, detail: &str) -> AnyElement {
        let p = self.palette;
        div()
            .flex()
            .items_center()
            .gap(px(14.))
            .p(px(18.))
            .rounded(px(p.radius))
            .bg(p.panel)
            .border_1()
            .border_color(p.outline)
            .child(
                div()
                    .size(px(42.))
                    .rounded_full()
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.outline)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icons::icon(icon, 19.0, p.accent)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .flex_1()
                    .min_w(px(0.))
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .child(title.to_string()),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(p.secondary)
                            .child(detail.to_string()),
                    ),
            )
            .into_any_element()
    }

    fn toggle_row(
        &self,
        id: &'static str,
        title: &str,
        description: &str,
        on: bool,
        cx: &mut Context<Self>,
        action: fn(&mut SpruceApp, &mut Context<SpruceApp>),
    ) -> AnyElement {
        let p = self.palette;
        div()
            .id(id)
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .px(px(10.))
            .py(px(9.))
            .rounded(px(p.radius_sm))
            .bg(p.surface)
            .hover(|style| style.bg(p.surface_hover))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                action(this, cx);
            }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .flex_1()
                    .min_w(px(0.))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .text_color(p.text)
                            .child(title.to_string()),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(p.dim)
                            .child(description.to_string()),
                    ),
            )
            .child(
                div()
                    .w(px(34.))
                    .h(px(18.))
                    .p(px(2.))
                    .flex_none()
                    .rounded_full()
                    .bg(if on { p.accent } else { p.surface_active })
                    .flex()
                    .items_center()
                    .when(on, |el| el.justify_end())
                    .child(
                        div()
                            .size(px(14.))
                            .rounded_full()
                            .bg(if on { p.on_accent } else { p.secondary }),
                    ),
            )
            .into_any_element()
    }

    fn track_row(
        &self,
        track: &Track,
        index: Option<usize>,
        context_uri: Option<String>,
        removable_recent: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = self.palette;
        let current = self
            .playback
            .as_ref()
            .and_then(|pb| pb.item.as_ref())
            .is_some_and(|item| {
                if !item.uri.is_empty() && !track.uri.is_empty() {
                    item.uri == track.uri
                } else {
                    item.id == track.id
                }
            });
        let is_playing = current
            && self
                .playback
                .as_ref()
                .map(|pb| pb.is_playing)
                .unwrap_or(false);
        let track_for_click = track.clone();
        let queued_track = track.clone();
        let menu_track = track.clone();
        let menu_context = context_uri.clone();
        let menu_track_secondary = track.clone();
        let menu_context_secondary = context_uri.clone();
        let id = format!(
            "track-{}-{}-{}",
            track.id,
            index.unwrap_or(0),
            track.uri
        );

        div()
            .id(id)
            .w_full()
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(12.))
            .py(px(if p.compact { 5. } else { 9. }))
            .rounded(px(p.radius_sm))
            .bg(if current {
                p.surface
            } else {
                p.panel.opacity(0.0)
            })
            .hover(|style| style.bg(p.surface_hover))
            .cursor_pointer()
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                if event.standard_click() {
                    this.play_track(
                        track_for_click.clone(),
                        context_uri.clone(),
                        cx,
                    );
                }
            }))
            .on_aux_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.track_menu = Some(TrackMenuState {
                    track: menu_track_secondary.clone(),
                    context_uri: menu_context_secondary.clone(),
                    queue_index: None,
                    from_recent: removable_recent,
                    position: event.position(),
                });
                cx.notify();
            }))
            .when_some(index, |el, index| {
                el.child(
                    div()
                        .w(px(22.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(is_playing, |el| el.child(equalizer(p)))
                        .when(!is_playing, |el| {
                            el.child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(if current { p.accent } else { p.dim })
                                    .child(format!("{}", index + 1)),
                            )
                        }),
                )
            })
            .child(track_cover(track, if p.compact { 32. } else { 40. }, p))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(if current { p.accent } else { p.text })
                            .text_ellipsis()
                            .child(track.name.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(p.secondary)
                            .text_ellipsis()
                            .child(track.artist_line()),
                    ),
            )
            .child(
                div()
                    .w(px(160.))
                    .flex_none()
                    .text_size(px(11.5))
                    .text_color(p.dim)
                    .text_ellipsis()
                    .child(
                        track
                            .album
                            .as_ref()
                            .map(|album| album.name.clone())
                            .unwrap_or_default(),
                    ),
            )
            .child(
                div()
                    .w(px(42.))
                    .flex_none()
                    .text_size(px(11.))
                    .text_color(p.dim)
                    .child(format_duration(track.duration_ms)),
            )
            .child(
                div()
                    .id(format!(
                        "queue-btn-{}-{}-{}",
                        track.id,
                        index.unwrap_or(usize::MAX),
                        track.uri
                    ))
                    .h(px(26.))
                    .px(px(9.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(p.radius_sm))
                    .bg(p.panel)
                    .border_1()
                    .border_color(p.outline)
                    .hover(|style| style.bg(p.surface_hover).border_color(p.accent.opacity(0.6)))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .text_size(px(10.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(p.secondary)
                    .child(icons::icon(Icon::Plus, 11.0, p.secondary))
                    .child("Queue")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.queue_track(queued_track.clone(), cx);
                    })),
            )
            .when(removable_recent, |el| {
                let remove_track = track.clone();
                el.child(
                    div()
                        .id(format!("recent-remove-{}-{}", track.id, track.uri))
                        .size(px(26.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(p.radius_sm))
                        .hover(move |style| style.bg(p.danger.opacity(0.14)))
                        .cursor_pointer()
                        .child(icons::icon(Icon::Close, 13.0, p.danger))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.remove_recent_track(remove_track.clone(), cx);
                        })),
                )
            })
            .child(
                div()
                    .id(format!(
                        "track-menu-{}-{}-{}",
                        track.id,
                        index.unwrap_or(usize::MAX),
                        track.uri
                    ))
                    .size(px(26.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(p.radius_sm))
                    .hover(|style| style.bg(p.surface_hover))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        this.track_menu = Some(TrackMenuState {
                            track: menu_track.clone(),
                            context_uri: menu_context.clone(),
                            queue_index: None,
                            from_recent: removable_recent,
                            position: event.position(),
                        });
                        cx.notify();
                    }))
                    .child(menu_dots(p)),
            )
            .into_any_element()
    }

    fn playlist_card(&self, playlist: &Playlist, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let id_for_click = playlist.id.clone();
        div()
            .id(format!("playlist-card-{}", playlist.id))
            .w_full()
            .min_w(px(0.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(10.))
            .rounded(px(p.radius))
            .bg(p.panel)
            .border_1()
            .border_color(p.outline)
            .hover(|style| style.bg(p.surface_hover).border_color(p.accent.opacity(0.6)))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.open_detail("playlist", id_for_click.clone(), cx);
            }))
            .child(
                div()
                    .relative()
                    .w_full()
                    .aspect_square()
                    .rounded(px(p.radius_sm))
                    .overflow_hidden()
                    .bg(p.surface)
                    .child(cover_images_fill(&playlist.images, 1, &playlist.name, p))
                    .child(
                        div()
                            .absolute()
                            .right(px(8.))
                            .bottom(px(8.))
                            .size(px(30.))
                            .rounded_full()
                            .bg(p.accent)
                            .opacity(0.94)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icons::icon(Icon::Play, 12.0, p.on_accent)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .px(px(2.))
                    .pb(px(2.))
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_ellipsis()
                            .child(playlist.name.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(p.dim)
                            .text_ellipsis()
                            .child(format!("{} tracks · {}", playlist.total_tracks, playlist.owner)),
                    ),
            )
            .into_any_element()
    }

    fn playlist_grid(&self, playlists: &[Playlist], cx: &mut Context<Self>) -> AnyElement {
        div()
            .grid()
            .grid_cols(4)
            .gap(px(14.))
            .w_full()
            .children(
                playlists
                    .iter()
                    .map(|playlist| self.playlist_card(playlist, cx)),
            )
            .into_any_element()
    }

    fn artist_card(&self, artist: &Artist, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let id = artist.id.clone();
        let subtitle = if !artist.genres.is_empty() {
            artist
                .genres
                .iter()
                .take(2)
                .cloned()
                .collect::<Vec<_>>()
                .join(" · ")
        } else if artist.followers > 0 {
            format!("{} followers", artist.followers)
        } else {
            "Artist".to_string()
        };
        div()
            .id(format!("artist-card-{}", artist.key()))
            .w_full()
            .min_w(px(0.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(10.))
            .p(px(12.))
            .rounded(px(p.radius))
            .bg(p.panel)
            .border_1()
            .border_color(p.outline)
            .when(!id.is_empty(), |el| {
                el.hover(|style| style.bg(p.surface_hover).border_color(p.accent.opacity(0.6)))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open_detail("artist", id.clone(), cx);
                    }))
            })
            .child(
                div()
                    .relative()
                    .w_full()
                    .aspect_square()
                    .rounded_full()
                    .overflow_hidden()
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.outline)
                    .child(cover_images_fill(&artist.images, 1, &artist.name, p)),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(2.))
                    .child(
                        div()
                            .w_full()
                            .text_center()
                            .text_size(px(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_ellipsis()
                            .child(artist.name.clone()),
                    )
                    .child(
                        div()
                            .w_full()
                            .text_center()
                            .text_size(px(11.))
                            .text_color(p.dim)
                            .text_ellipsis()
                            .child(subtitle),
                    ),
            )
            .into_any_element()
    }

    fn artist_grid(&self, artists: &[Artist], cx: &mut Context<Self>) -> AnyElement {
        div()
            .grid()
            .grid_cols(4)
            .gap(px(14.))
            .w_full()
            .children(artists.iter().map(|artist| self.artist_card(artist, cx)))
            .into_any_element()
    }

    fn home_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let name = self
            .profile
            .as_ref()
            .map(|profile| profile.name().to_string())
            .unwrap_or_else(|| "there".to_string());
        let recent_count = self.recent.len();
        let playlist_count = self.playlists.len();

        let recent_rows: Vec<AnyElement> = self
            .recent
            .iter()
            .enumerate()
            .map(|(index, track)| self.track_row(track, Some(index), None, true, cx))
            .collect();

        let first_playlists = &self.playlists[..self.playlists.len().min(4)];
        let playlist_section = if self.playlists.is_empty() {
            div()
                .flex()
                .items_center()
                .gap(px(14.))
                .p(px(18.))
                .rounded(px(p.radius))
                .bg(p.panel)
                .border_1()
                .border_color(p.outline)
                .child(
                    div()
                        .size(px(40.))
                        .rounded_full()
                        .bg(p.surface)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icons::icon(Icon::ListMusic, 18.0, p.dim)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::MEDIUM)
                                .child("No playlists yet"),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(p.secondary)
                                .child("Press Refresh, or add a playlist in Spotify first."),
                        ),
                )
                .into_any_element()
        } else {
            self.playlist_grid(first_playlists, cx)
        };

        let chip = |icon: Icon, label: String| {
            div()
                .flex()
                .items_center()
                .gap(px(5.))
                .px(px(9.))
                .py(px(4.))
                .rounded_full()
                .bg(p.panel.opacity(0.85))
                .border_1()
                .border_color(p.outline)
                .text_size(px(10.5))
                .text_color(p.secondary)
                .child(icons::icon(icon, 11.0, p.dim))
                .child(label)
        };

        let primary_action = if recent_count == 0 {
            div()
                .id("home-find-music")
                .h(px(40.))
                .px(px(18.))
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
                .child(icons::icon(Icon::Search, 13.0, p.on_accent))
                .child("Find music")
                .on_click(cx.listener(|this, _, _, cx| this.navigate(View::Search, cx)))
                .into_any_element()
        } else {
            div()
                .id("play-recent")
                .h(px(40.))
                .px(px(18.))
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
                .child("Play recently played")
                .on_click(cx.listener(|this, _, _, cx| this.play_recent(cx)))
                .into_any_element()
        };

        let banner = div()
            .relative()
            .overflow_hidden()
            .w_full()
            .p(px(26.))
            .rounded(px(p.radius))
            .bg(linear_gradient(
                125.,
                linear_color_stop(p.surface, 0.0),
                linear_color_stop(mix(p.surface, p.accent, 0.2), 1.0),
            ))
            .border_1()
            .border_color(p.outline)
            .flex()
            .items_center()
            .justify_between()
            .gap(px(20.))
            .child(
                div()
                    .absolute()
                    .right(px(-42.))
                    .top(px(-92.))
                    .size(px(260.))
                    .rounded_full()
                    .bg(p.accent.opacity(0.08)),
            )
            .child(
                div()
                    .absolute()
                    .right(px(110.))
                    .bottom(px(-118.))
                    .size(px(210.))
                    .rounded_full()
                    .bg(p.accent.opacity(0.05)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .min_w(px(0.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(7.))
                            .child(div().size(px(6.)).rounded_full().bg(p.accent))
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.accent)
                                    .child("HOME"),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(29.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_ellipsis()
                            .child(format!("{}, {name}", time_greeting())),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(p.secondary)
                            .child("Your music, right where you left it."),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .pt(px(4.))
                            .child(chip(Icon::Music, format!("{recent_count} recent")))
                            .child(chip(Icon::ListMusic, format!("{playlist_count} playlists"))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .flex_none()
                    .child(primary_action)
                    .child(
                        div()
                            .id("home-refresh")
                            .h(px(40.))
                            .px(px(14.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap(px(7.))
                            .rounded(px(p.radius_sm))
                            .bg(p.panel.opacity(0.9))
                            .border_1()
                            .border_color(p.outline)
                            .hover(|style| style.bg(p.surface_hover))
                            .cursor_pointer()
                            .text_size(px(12.))
                            .text_color(p.secondary)
                            .child(icons::icon(
                                Icon::Refresh,
                                13.0,
                                if self.home_loading { p.accent } else { p.secondary },
                            ))
                            .child("Refresh")
                            .on_click(cx.listener(|this, _, _, cx| this.refresh_home(cx))),
                    ),
            );

        let recent_body = if recent_rows.is_empty() {
            div()
                .flex()
                .items_center()
                .gap(px(14.))
                .p(px(18.))
                .rounded(px(p.radius))
                .bg(p.panel)
                .border_1()
                .border_color(p.outline)
                .child(
                    div()
                        .size(px(42.))
                        .rounded_full()
                        .bg(p.surface)
                        .border_1()
                        .border_color(p.outline)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icons::icon(Icon::Music, 19.0, p.accent)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .flex_1()
                        .min_w(px(0.))
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::MEDIUM)
                                .child("No recent tracks"),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(p.secondary)
                                .child("Play something in Spruce or Spotify and it will show up here."),
                        ),
                )
                .child(
                    div()
                        .id("home-empty-search")
                        .h(px(34.))
                        .px(px(12.))
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .gap(px(6.))
                        .rounded(px(p.radius_sm))
                        .bg(p.surface)
                        .border_1()
                        .border_color(p.outline)
                        .hover(|style| style.bg(p.surface_hover))
                        .cursor_pointer()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(p.secondary)
                        .child(icons::icon(Icon::Search, 12.0, p.secondary))
                        .child("Search")
                        .on_click(cx.listener(|this, _, _, cx| this.navigate(View::Search, cx))),
                )
                .into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .gap(px(3.))
                .p(px(6.))
                .rounded(px(p.radius))
                .bg(p.panel.opacity(0.6))
                .border_1()
                .border_color(p.outline)
                .children(recent_rows)
                .into_any_element()
        };

        let recent_subtitle = if recent_count == 0 {
            "Songs you've played recently will show up here".to_string()
        } else {
            format!("{} unique tracks you've played recently", recent_count)
        };

        let mut content = div()
            .flex()
            .flex_col()
            .gap(px(26.))
            .child(banner)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .child(self.section_header("Jump back in", &recent_subtitle))
                            .when(!self.recent.is_empty(), |el| {
                                el.child(
                                    div()
                                        .id("clear-recent")
                                        .h(px(28.))
                                        .px(px(11.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .gap(px(5.))
                                        .rounded(px(p.radius_sm))
                                        .bg(p.panel)
                                        .border_1()
                                        .border_color(p.outline)
                                        .hover(|style| {
                                            style
                                                .bg(p.danger.opacity(0.12))
                                                .border_color(p.danger.opacity(0.5))
                                        })
                                        .cursor_pointer()
                                        .text_size(px(11.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(p.secondary)
                                        .child(icons::icon(Icon::Close, 11.0, p.secondary))
                                        .child("Clear all")
                                        .on_click(cx.listener(|this, _, _, cx| this.clear_recent(cx))),
                                )
                            }),
                    )
                    .child(recent_body),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .child(self.section_header("Your playlists", "Pick up where you left off"))
                            .when(self.playlists.len() > 4, |el| {
                                el.child(
                                    div()
                                        .id("home-view-library")
                                        .h(px(28.))
                                        .px(px(11.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .gap(px(5.))
                                        .rounded(px(p.radius_sm))
                                        .hover(|style| style.bg(p.surface_hover))
                                        .cursor_pointer()
                                        .text_size(px(11.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(p.secondary)
                                        .child("View all")
                                        .child(icons::icon(Icon::ArrowRight, 12.0, p.secondary))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.navigate(View::Library, cx)
                                        })),
                                )
                            }),
                    )
                    .child(playlist_section),
            );

        if self.show_recommendations {
            let preview = &self.recommended_playlists
                [..self.recommended_playlists.len().min(4)];
            let body = if self.recommended_playlists.is_empty() {
                if self.home_loading {
                    self.empty_panel(
                        Icon::Sparkles,
                        "Finding playlists for you…",
                        "Matching your favourite artists with public playlists.",
                    )
                } else {
                    self.empty_panel(
                        Icon::Sparkles,
                        "No recommendations yet",
                        "Like or listen to a few artists, then press Refresh.",
                    )
                }
            } else {
                self.playlist_grid(preview, cx)
            };
            content = content.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .child(self.section_header(
                                "Recommended playlists",
                                "Picked for you from your favourite artists",
                            ))
                            .when(!self.recommended_playlists.is_empty(), |el| {
                                el.child(
                                    div()
                                        .id("home-view-recommendations")
                                        .h(px(28.))
                                        .px(px(11.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .gap(px(5.))
                                        .rounded(px(p.radius_sm))
                                        .hover(|style| style.bg(p.surface_hover))
                                        .cursor_pointer()
                                        .text_size(px(11.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(p.secondary)
                                        .child("View all")
                                        .child(icons::icon(Icon::ArrowRight, 12.0, p.secondary))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.navigate(View::Recommendations, cx)
                                        })),
                                )
                            }),
                    )
                    .child(body),
            );
        }

        if self.show_favourites {
            let preview = &self.favourite_artists[..self.favourite_artists.len().min(4)];
            let body = if self.favourite_artists.is_empty() {
                if self.home_loading {
                    self.empty_panel(
                        Icon::Star,
                        "Finding your favourite artists…",
                        "Ranking artists from your library and listening.",
                    )
                } else {
                    self.empty_panel(
                        Icon::Star,
                        "No favourite artists yet",
                        "Like songs or save albums, then press Refresh.",
                    )
                }
            } else {
                self.artist_grid(preview, cx)
            };
            content = content.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .child(self.section_header(
                                "Favourite artists",
                                "Artists you follow and listen to most",
                            ))
                            .when(!self.favourite_artists.is_empty(), |el| {
                                el.child(
                                    div()
                                        .id("home-view-artists")
                                        .h(px(28.))
                                        .px(px(11.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .gap(px(5.))
                                        .rounded(px(p.radius_sm))
                                        .hover(|style| style.bg(p.surface_hover))
                                        .cursor_pointer()
                                        .text_size(px(11.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(p.secondary)
                                        .child("View all")
                                        .child(icons::icon(Icon::ArrowRight, 12.0, p.secondary))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.navigate(View::Artists, cx)
                                        })),
                                )
                            }),
                    )
                    .child(body),
            );
        }

        content.into_any_element()
    }

    fn recommendations_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let header = div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .text_size(px(10.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.accent)
                    .child("FOR YOU"),
            )
            .child(
                div()
                    .text_size(px(26.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Recommended playlists"),
            )
            .child(
                div()
                    .text_size(px(12.5))
                    .text_color(p.secondary)
                    .child("Public playlists picked to match your favourite artists."),
            );
        let body = if self.recommended_playlists.is_empty() {
            if self.home_loading {
                self.loading_block("Finding playlists for you…")
            } else {
                self.empty_panel(
                    Icon::Sparkles,
                    "No recommendations yet",
                    "Like or listen to a few artists, then press Refresh.",
                )
            }
        } else {
            self.playlist_grid(&self.recommended_playlists, cx)
        };
        div()
            .flex()
            .flex_col()
            .gap(px(20.))
            .child(header)
            .child(body)
            .into_any_element()
    }

    fn artists_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let header = div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .text_size(px(10.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.accent)
                    .child("FOR YOU"),
            )
            .child(
                div()
                    .text_size(px(26.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Favourite artists"),
            )
            .child(
                div()
                    .text_size(px(12.5))
                    .text_color(p.secondary)
                    .child("Artists from the music you follow, like, and listen to."),
            );
        let body = if self.favourite_artists.is_empty() {
            if self.home_loading {
                self.loading_block("Finding your favourite artists…")
            } else {
                self.empty_panel(
                    Icon::Star,
                    "No favourite artists yet",
                    "Like songs or save albums, then press Refresh.",
                )
            }
        } else {
            self.artist_grid(&self.favourite_artists, cx)
        };
        div()
            .flex()
            .flex_col()
            .gap(px(20.))
            .child(header)
            .child(body)
            .into_any_element()
    }

    fn search_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        if self.search_query.trim().is_empty() {
            return div()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(12.))
                .py(px(90.))
                .child(
                    div()
                        .size(px(58.))
                        .rounded_full()
                        .bg(p.surface)
                        .border_1()
                        .border_color(p.outline)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icons::icon(Icon::Search, 24.0, p.accent)),
                )
                .child(
                    div()
                        .text_size(px(20.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Search Spotify"),
                )
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(p.secondary)
                        .child("Type a song, album, artist or playlist in the bar above and press Enter."),
                )
                .into_any_element();
        }
        if self.search_loading {
            return self.loading_block("Searching Spotify…").into_any_element();
        }
        let results = &self.search_results;
        let is_empty = results.tracks.is_empty()
            && results.playlists.is_empty()
            && results.albums.is_empty()
            && results.artists.is_empty();

        let mut column = div()
            .flex()
            .flex_col()
            .gap(px(22.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(
                        div()
                            .text_size(px(10.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.accent)
                            .child("SEARCH"),
                    )
                    .child(
                        div()
                            .text_size(px(26.))
                            .font_weight(FontWeight::BOLD)
                            .child(format!("Results for “{}”", self.search_query)),
                    ),
            );

        if is_empty {
            column = column.child(
                div()
                    .p(px(20.))
                    .rounded(px(p.radius))
                    .bg(p.panel)
                    .border_1()
                    .border_color(p.outline)
                    .text_size(px(13.))
                    .text_color(p.secondary)
                    .child("No matches. Try a different search."),
            );
        }

        if !results.tracks.is_empty() {
            column = column.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(self.section_title("Songs"))
                    .children(
                        results
                            .tracks
                            .iter()
                            .enumerate()
                            .map(|(index, track)| self.track_row(track, Some(index), None, false, cx)),
                    ),
            );
        }
        if !results.artists.is_empty() {
            column = column.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(self.section_title("Artists"))
                    .child(
                        div()
                            .flex()
                            .gap(px(12.))
                            .children(results.artists.iter().map(|artist| {
                                let id_for_click = artist.id.clone();
                                div()
                                    .id(format!("artist-card-{}", artist.id))
                                    .w(px(176.))
                                    .p(px(12.))
                                    .rounded(px(p.radius))
                                    .bg(p.panel)
                                    .border_1()
                                    .border_color(p.outline)
                                    .hover(|style| style.bg(p.surface_hover))
                                    .cursor_pointer()
                                    .flex()
                                    .flex_col()
                                    .items_center()
                                    .gap(px(8.))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.open_detail("artist", id_for_click.clone(), cx);
                                    }))
                                    .child(cover_images(&artist.images, 1, &artist.name, 120.0, p))
                                    .child(
                                        div()
                                            .text_size(px(13.))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_ellipsis()
                                            .child(artist.name.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.))
                                            .text_color(p.dim)
                                            .child(if artist.followers > 0 {
                                                format!("{} followers", artist.followers)
                                            } else {
                                                "Artist".to_string()
                                            }),
                                    )
                                    .into_any_element()
                            })),
                    ),
            );
        }
        if !results.albums.is_empty() {
            column = column.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(self.section_title("Albums"))
                    .child(
                        div()
                            .flex()
                            .gap(px(12.))
                            .children(results.albums.iter().map(|album| {
                                let id_for_click = album.id.clone();
                                div()
                                    .id(format!("album-card-{}", album.id))
                                    .w(px(176.))
                                    .p(px(10.))
                                    .rounded(px(p.radius))
                                    .bg(p.panel)
                                    .border_1()
                                    .border_color(p.outline)
                                    .hover(|style| style.bg(p.surface_hover))
                                    .cursor_pointer()
                                    .flex()
                                    .flex_col()
                                    .gap(px(8.))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.open_detail("album", id_for_click.clone(), cx);
                                    }))
                                    .child(cover_images(&album.images, 1, &album.name, 154.0, p))
                                    .child(
                                        div()
                                            .text_size(px(13.))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_ellipsis()
                                            .child(album.name.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.))
                                            .text_color(p.dim)
                                            .text_ellipsis()
                                            .child(album.release_date.get(..4).unwrap_or("").to_string()),
                                    )
                                    .into_any_element()
                            })),
                    ),
            );
        }
        if !results.playlists.is_empty() {
            column = column.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(self.section_title("Playlists"))
                    .child(self.playlist_grid(&results.playlists[..results.playlists.len().min(8)], cx)),
            );
        }
        column.into_any_element()
    }

    fn queue_row(
        &self,
        track: &Track,
        queue_index: Option<usize>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = self.palette;
        let current = queue_index.is_none()
            && self
                .playback
                .as_ref()
                .and_then(|pb| pb.item.as_ref())
                .is_some_and(|item| {
                    if !item.uri.is_empty() && !track.uri.is_empty() {
                        item.uri == track.uri
                    } else {
                        item.id == track.id
                    }
                });
        let track_for_click = track.clone();
        let menu_track_click = track.clone();
        let menu_track_secondary = track.clone();
        let remove_uri = track.uri.clone();
        let remove_name = track.name.clone();
        let row_id = format!("queue-track-{}-{}", track.id, track.uri);
        div()
            .id(row_id)
            .w_full()
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(12.))
            .py(px(if p.compact { 5. } else { 9. }))
            .rounded(px(p.radius_sm))
            .bg(if current { p.surface } else { p.panel.opacity(0.0) })
            .when(!current, |el| {
                el.hover(|style| style.bg(p.surface_hover))
            })
            .cursor_pointer()
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                if event.standard_click() && !current {
                    this.play_track(track_for_click.clone(), None, cx);
                }
            }))
            .on_aux_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.track_menu = Some(TrackMenuState {
                    track: menu_track_secondary.clone(),
                    context_uri: None,
                    queue_index,
                    from_recent: false,
                    position: event.position(),
                });
                cx.notify();
            }))
            .child(track_cover(track, if p.compact { 32. } else { 40. }, p))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(if current { p.accent } else { p.text })
                            .text_ellipsis()
                            .child(track.name.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(p.secondary)
                            .text_ellipsis()
                            .child(track.artist_line()),
                    ),
            )
            .child(
                div()
                    .w(px(150.))
                    .flex_none()
                    .text_size(px(11.5))
                    .text_color(p.dim)
                    .text_ellipsis()
                    .child(
                        track
                            .album
                            .as_ref()
                            .map(|album| album.name.clone())
                            .unwrap_or_default(),
                    ),
            )
            .child(
                div()
                    .w(px(42.))
                    .flex_none()
                    .text_size(px(11.))
                    .text_color(p.dim)
                    .child(format_duration(track.duration_ms)),
            )
            .child(
                div()
                    .w(px(48.))
                    .flex_none()
                    .flex()
                    .justify_end()
                    .text_size(px(10.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if current { p.accent } else { p.dim })
                    .child(if current { "NOW" } else { "PLAY" }),
            )
            .when_some(queue_index, |el, index| {
                let remove_uri = remove_uri.clone();
                let remove_name = remove_name.clone();
                el.child(
                    div()
                        .id(format!("queue-remove-{}-{}", index, track.uri))
                        .size(px(26.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(p.radius_sm))
                        .hover(|style| style.bg(p.surface_hover))
                        .cursor_pointer()
                        .text_color(p.danger)
                        .child(icons::icon(Icon::Close, 14.0, p.danger))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.remove_from_queue(
                                Some(index),
                                &remove_uri,
                                &remove_name,
                                cx,
                            );
                        })),
                )
            })
            .child(
                div()
                    .id(format!(
                        "queue-menu-{}-{}",
                        queue_index.unwrap_or(usize::MAX),
                        track.uri
                    ))
                    .size(px(26.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(p.radius_sm))
                    .hover(|style| style.bg(p.surface_hover))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        this.track_menu = Some(TrackMenuState {
                            track: menu_track_click.clone(),
                            context_uri: None,
                            queue_index,
                            from_recent: false,
                            position: event.position(),
                        });
                        cx.notify();
                    }))
                    .child(menu_dots(p)),
            )
            .into_any_element()
    }

    fn queue_view(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let currently = self.queue.currently_playing.clone();
        let upcoming = self.queue.queue.clone();
        let loading = self.queue_loading;
        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(
                        div()
                            .text_size(px(10.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.accent)
                            .child("QUEUE"),
                    )
                    .child(
                        div()
                            .text_size(px(26.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Up next"),
                    ),
            )
            .child(
                div()
                    .id("queue-refresh")
                    .h(px(34.))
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
                    .gap(px(7.))
                    .child(icons::icon(
                        Icon::Refresh,
                        14.0,
                        if loading { p.accent } else { p.secondary },
                    ))
                    .child(if loading { "Refreshing…" } else { "Refresh" })
                    .on_click(cx.listener(|this, _, _, cx| this.refresh_queue(cx))),
            );
        let empty = |message: &str| {
            div()
                .p(px(18.))
                .rounded(px(p.radius))
                .bg(p.panel)
                .border_1()
                .border_color(p.outline)
                .text_size(px(12.5))
                .text_color(p.secondary)
                .child(message.to_string())
                .into_any_element()
        };
        let mut content = div().flex().flex_col().gap(px(22.)).child(header);
        if loading && currently.is_none() && upcoming.is_empty() {
            content = content.child(self.loading_block("Loading queue…"));
        } else {
            let now_playing = match &currently {
                Some(track) => self.queue_row(track, None, cx),
                None => empty("Nothing is playing right now."),
            };
            let upcoming_rows: Vec<AnyElement> = upcoming
                .iter()
                .enumerate()
                .map(|(index, track)| self.queue_row(track, Some(index), cx))
                .collect();
            let up_next = if upcoming_rows.is_empty() {
                empty("Queue is empty. Use “+ Queue” on any song.")
            } else {
                div()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .children(upcoming_rows)
                    .into_any_element()
            };
            content = content
                .child(self.section_title("Now playing"))
                .child(now_playing)
                .child(self.section_title(&format!("Up next · {}", upcoming.len())))
                .child(up_next);
        }
        content.into_any_element()
    }

    fn library_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let liked_card = div()
            .id("liked-songs-card")
            .w_full()
            .p(px(18.))
            .rounded(px(p.radius))
            .bg(linear_gradient(
                120.,
                linear_color_stop(p.accent.opacity(0.35), 0.0),
                linear_color_stop(p.surface, 1.0),
            ))
            .border_1()
            .border_color(p.outline)
            .hover(|style| style.bg(p.surface_hover))
            .cursor_pointer()
            .flex()
            .items_center()
            .gap(px(16.))
            .on_click(cx.listener(|this, _, _, cx| this.open_detail("liked", "", cx)))
            .child(
                div()
                    .size(px(64.))
                    .rounded(px(p.radius_sm))
                    .bg(p.accent)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icons::icon(Icon::HeartFilled, 28.0, p.on_accent)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(
                        div()
                            .text_size(px(18.))
                            .font_weight(FontWeight::BOLD)
                            .child("Liked Songs"),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(p.secondary)
                            .child("Your saved collection from Spotify"),
                    ),
            )
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .text_size(px(12.))
                    .text_color(p.accent)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Open")
                    .child(icons::icon(Icon::ArrowRight, 13.0, p.accent)),
            );

        let body = if self.playlists.is_empty() {
            div()
                .p(px(18.))
                .rounded(px(p.radius))
                .bg(p.panel)
                .border_1()
                .border_color(p.outline)
                .text_size(px(13.))
                .text_color(p.secondary)
                .child("No playlists loaded yet. Refresh or sign in again.")
                .into_any_element()
        } else {
            self.playlist_grid(&self.playlists, cx)
        };

        div()
            .flex()
            .flex_col()
            .gap(px(20.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(
                        div()
                            .text_size(px(10.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.accent)
                            .child("LIBRARY"),
                    )
                    .child(
                        div()
                            .text_size(px(26.))
                            .font_weight(FontWeight::BOLD)
                            .child("Your Library"),
                    ),
            )
            .child(liked_card)
            .child(self.section_header("Playlists", "Your saved mixes and collections"))
            .child(body)
            .into_any_element()
    }

    fn detail_view(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        if self.detail_loading {
            return self.loading_block("Loading…").into_any_element();
        }
        if self.detail.is_none() {
            return div()
                .flex()
                .flex_col()
                .gap(px(12.))
                .items_start()
                .child(self.section_title("Could not load this view"))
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
            .child(self.section_title("Tracks"))
            .child(tracks_section)
            .into_any_element()
    }

    fn loading_block(&self, label: &str) -> AnyElement {
        let p = self.palette;
        div()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(10.))
            .py(px(90.))
            .text_color(p.secondary)
            .text_size(px(13.))
            .child(
                div()
                    .size(px(10.))
                    .rounded_full()
                    .bg(p.accent)
                    .with_animation(
                        "loading-pulse",
                        Animation::new(Duration::from_millis(700))
                            .repeat()
                            .with_max_fps(30.0)
                            .with_easing(ease_in_out),
                        |el, delta| el.opacity(0.3 + 0.7 * delta),
                    ),
            )
            .child(label.to_string())
            .into_any_element()
    }

    fn content_view(&mut self, cx: &mut Context<Self>) -> AnyElement {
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

    fn progress_bar(&self, cx: &mut Context<Self>) -> AnyElement {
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

    fn volume_bar(&self, cx: &mut Context<Self>) -> AnyElement {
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

    fn track_menu_panel(&self, menu: &TrackMenuState, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let track = menu.track.clone();
        let item = |id: String,
                    icon: Icon,
                    label: String,
                    danger: bool,
                    action: Box<dyn Fn(&mut SpruceApp, &mut Context<SpruceApp>)>|
         -> AnyElement {
            let text_color = if danger { p.danger } else { p.text };
            div()
                .id(id)
                .w_full()
                .flex()
                .items_center()
                .gap(px(10.))
                .px(px(10.))
                .py(px(8.))
                .rounded(px(p.radius_sm))
                .hover(move |style| {
                    style.bg(if danger {
                        p.danger.opacity(0.14)
                    } else {
                        p.surface_hover
                    })
                })
                .cursor_pointer()
                .text_size(px(12.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(text_color)
                .child(icons::icon(
                    icon,
                    15.0,
                    if danger { p.danger } else { p.secondary },
                ))
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.track_menu = None;
                    action(this, cx);
                    cx.notify();
                }))
                .into_any_element()
        };
        let separator = || {
            div()
                .w_full()
                .h(px(1.))
                .my(px(4.))
                .bg(p.outline)
                .into_any_element()
        };

        let mut panel = div()
            .id("track-context-menu")
            .w(px(246.))
            .p(px(6.))
            .rounded(px(p.radius))
            .bg(p.bg_elevated)
            .border_1()
            .border_color(p.outline)
            .shadow_lg()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(
                div()
                    .px(px(10.))
                    .pt(px(6.))
                    .pb(px(8.))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_ellipsis()
                            .child(track.name.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(10.5))
                            .text_color(p.dim)
                            .text_ellipsis()
                            .child(track.artist_line()),
                    ),
            )
            .child(separator());

        let play_track = track.clone();
        let play_context = menu.context_uri.clone();
        panel = panel.child(item(
            "menu-play-now".to_string(),
            Icon::Play,
            "Play now".to_string(),
            false,
            Box::new(move |this, cx| {
                this.play_track(play_track.clone(), play_context.clone(), cx);
            }),
        ));

        let queue_track = track.clone();
        panel = panel.child(item(
            "menu-add-queue".to_string(),
            Icon::Plus,
            "Add to queue".to_string(),
            false,
            Box::new(move |this, cx| {
                this.queue_track(queue_track.clone(), cx);
            }),
        ));

        if let Some(index) = menu.queue_index {
            let uri = track.uri.clone();
            let name = track.name.clone();
            panel = panel.child(item(
                format!("menu-remove-queue-{index}"),
                Icon::Close,
                "Remove from queue".to_string(),
                true,
                Box::new(move |this, cx| {
                    this.remove_from_queue(Some(index), &uri, &name, cx);
                }),
            ));
        }

        if menu.from_recent {
            let recent_track = track.clone();
            panel = panel.child(item(
                "menu-remove-recent".to_string(),
                Icon::Close,
                "Remove from Jump back in".to_string(),
                true,
                Box::new(move |this, cx| {
                    this.remove_recent_track(recent_track.clone(), cx);
                }),
            ));
        }

        let artist = track
            .artists
            .iter()
            .find(|artist| !artist.id.is_empty())
            .cloned();
        let album = track
            .album
            .as_ref()
            .filter(|album| !album.id.is_empty())
            .cloned();
        if artist.is_some() || album.is_some() || !track.id.is_empty() {
            panel = panel.child(separator());
        }
        if let Some(artist) = artist {
            let artist_id = artist.id.clone();
            panel = panel.child(item(
                "menu-go-artist".to_string(),
                Icon::Music,
                "Go to artist".to_string(),
                false,
                Box::new(move |this, cx| {
                    this.open_detail("artist", artist_id.clone(), cx);
                }),
            ));
        }
        if let Some(album) = album {
            let album_id = album.id.clone();
            panel = panel.child(item(
                "menu-go-album".to_string(),
                Icon::Disc,
                "Go to album".to_string(),
                false,
                Box::new(move |this, cx| {
                    this.open_detail("album", album_id.clone(), cx);
                }),
            ));
        }
        if !track.id.is_empty() {
            let link = format!("https://open.spotify.com/track/{}", track.id);
            panel = panel.child(item(
                "menu-copy-link".to_string(),
                Icon::ExternalLink,
                "Copy song link".to_string(),
                false,
                Box::new(move |this, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(link.clone()));
                    this.set_toast("Copied song link.", false);
                }),
            ));
        }

        panel.into_any_element()
    }

    fn device_menu(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let devices = self.effective_devices();
        let active_id = self
            .playback
            .as_ref()
            .and_then(|pb| pb.device.as_ref())
            .map(|device| device.id.clone());
        let preferred = self.preferred_device_id.clone();

        let rows: Vec<AnyElement> = devices
            .into_iter()
            .map(|device| {
                let is_active = active_id.as_deref() == Some(device.id.as_str());
                let is_preferred = preferred.as_deref() == Some(device.id.as_str());
                let is_local = device.id == self.local.device_id;
                let device_for_click = device.clone();
                div()
                    .id(format!("device-{}", device.id))
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .p(px(10.))
                    .rounded(px(p.radius_sm))
                    .bg(if is_preferred || is_active {
                        p.surface
                    } else {
                        p.panel
                    })
                    .hover(|style| style.bg(p.surface_hover))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select_device(device_for_click.clone(), cx);
                    }))
                    .child(
                        div()
                            .size(px(32.))
                            .rounded(px(p.radius_sm))
                            .bg(if is_local {
                                p.accent.opacity(0.18)
                            } else {
                                p.surface_active
                            })
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icons::icon(
                                if is_local { Icon::Music } else { Icon::Disc },
                                15.0,
                                if is_local { p.accent } else { p.secondary },
                            )),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_ellipsis()
                                    .child(device.name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(p.dim)
                                    .child(if is_local {
                                        "This computer · local playback".to_string()
                                    } else if is_active {
                                        format!("{} · active", device.kind)
                                    } else {
                                        device.kind.clone()
                                    }),
                            ),
                    )
                    .when(is_active || is_preferred, |el| {
                        el.child(
                            div()
                                .text_size(px(10.))
                                .text_color(p.accent)
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(if is_active { "ACTIVE" } else { "SELECTED" }),
                        )
                    })
                    .into_any_element()
            })
            .collect();

        div()
            .id("device-menu")
            .absolute()
            .right(px(20.))
            .bottom(px(96.))
            .w(px(310.))
            .p(px(10.))
            .rounded(px(p.radius))
            .bg(p.bg_elevated)
            .border_1()
            .border_color(p.outline)
            .shadow_lg()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(8.))
                    .py(px(4.))
                    .child(
                        div()
                            .text_size(px(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.dim)
                            .child("PLAYBACK DEVICE"),
                    )
                    .child(
                        div()
                            .id("devices-refresh")
                            .px(px(7.))
                            .py(px(3.))
                            .rounded(px(p.radius_sm))
                            .bg(p.surface)
                            .hover(|style| style.bg(p.surface_hover))
                            .cursor_pointer()
                            .text_size(px(10.5))
                            .text_color(p.secondary)
                            .child("Refresh")
                            .on_click(cx.listener(|this, _, _, cx| this.refresh_devices(cx))),
                    ),
            )
            .children(rows)
            .when(devices_empty(&self.devices, &self.local), |el| {
                el.child(
                    div()
                        .p(px(10.))
                        .text_size(px(12.))
                        .text_color(p.dim)
                        .child("No devices found. Open Spotify somewhere, or start local playback from Themes."),
                )
            })
            .into_any_element()
    }

    fn player_footer(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let track = self
            .playback
            .as_ref()
            .and_then(|pb| pb.item.as_ref())
            .cloned();
        let is_playing = self
            .playback
            .as_ref()
            .map(|pb| pb.is_playing)
            .unwrap_or(false);
        let shuffle = self
            .playback
            .as_ref()
            .map(|pb| pb.shuffle_state)
            .unwrap_or(false);
        let repeat = self
            .playback
            .as_ref()
            .map(|pb| pb.repeat_state.clone())
            .unwrap_or_else(|| "off".to_string());
        let progress = self
            .playback
            .as_ref()
            .map(|pb| pb.progress_ms)
            .unwrap_or(0);
        let duration = track
            .as_ref()
            .map(|track| track.duration_ms)
            .unwrap_or(0);

        let device_label = self
            .playback
            .as_ref()
            .and_then(|pb| pb.device.as_ref())
            .map(|device| device.name.clone())
            .or_else(|| self.local.running.then(|| self.local.device_name.clone()))
            .unwrap_or_else(|| "No device".to_string());

        let track_info = if let Some(track) = &track {
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .flex_1()
                .min_w(px(0.))
                .child(track_cover(track, 52.0, p))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .min_w(px(0.))
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_ellipsis()
                                .child(track.name.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(p.secondary)
                                .text_ellipsis()
                                .child(track.artist_line()),
                        ),
                )
        } else {
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .flex_1()
                .min_w(px(0.))
                .child(cover("Spruce", 52.0, p))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::MEDIUM)
                                .child("Nothing playing"),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(p.dim)
                                .child("Pick a track to start listening"),
                        ),
                )
        };

        let control_button = |id: &'static str,
                              icon: Icon,
                              active: bool,
                              size_px: f32,
                              this_cx: &mut Context<Self>,
                              action: fn(&mut SpruceApp, &mut Context<SpruceApp>)| {
            div()
                .id(id)
                .size(px(size_px))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(if active { p.surface } else { p.panel.opacity(0.0) })
                .hover(|style| style.bg(p.surface_hover))
                .cursor_pointer()
                .on_click(this_cx.listener(move |this, _, _, cx| action(this, cx)))
                .child(icons::icon(
                    icon,
                    if size_px >= 40.0 { 18.0 } else { 15.0 },
                    if active { p.accent } else { p.secondary },
                ))
        };

        let shuffle_btn = control_button("btn-shuffle", Icon::Shuffle, shuffle, 32.0, cx, |this, cx| {
            this.toggle_shuffle(cx);
        });
        let previous_btn =
            control_button("btn-previous", Icon::SkipPrevious, false, 32.0, cx, |this, cx| {
                this.previous_track(cx);
            });
        let next_btn = control_button("btn-next", Icon::SkipNext, false, 32.0, cx, |this, cx| {
            this.next_track(cx);
        });
        let repeat_active = repeat != "off";
        let repeat_icon = if repeat == "track" {
            Icon::RepeatOne
        } else {
            Icon::Repeat
        };
        let repeat_btn = control_button(
            "btn-repeat",
            repeat_icon,
            repeat_active,
            32.0,
            cx,
            |this, cx| this.cycle_repeat(cx),
        );
        let play_btn = div()
            .id("btn-play")
            .size(px(42.))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(p.accent)
            .hover(|style| style.bg(p.accent_hover))
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| this.toggle_play_pause(cx)))
            .child(icons::icon(
                if is_playing { Icon::Pause } else { Icon::Play },
                18.0,
                p.on_accent,
            ));

        let progress_bar = self.progress_bar(cx);
        let volume_bar = self.volume_bar(cx);

        let transport = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(6.))
            .flex_1()
            .max_w(px(520.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(shuffle_btn)
                    .child(previous_btn)
                    .child(play_btn)
                    .child(next_btn)
                    .child(repeat_btn),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .w(px(36.))
                            .text_size(px(10.5))
                            .text_color(p.dim)
                            .child(format_duration(progress)),
                    )
                    .child(div().flex_1().child(progress_bar))
                    .child(
                        div()
                            .w(px(36.))
                            .text_size(px(10.5))
                            .text_color(p.dim)
                            .flex()
                            .justify_end()
                            .child(format_duration(duration)),
                    ),
            );

        let menu_open = self.device_menu_open;
        let device_menu = if menu_open {
            Some(self.device_menu(cx))
        } else {
            None
        };

        let footer_inner = div()
            .relative()
            .h(px(92.))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(16.))
            .px(px(20.))
            .py(px(12.))
            .bg(linear_gradient(
                180.,
                linear_color_stop(p.panel, 0.0),
                linear_color_stop(p.bg_elevated, 1.0),
            ))
            .border_t_1()
            .border_color(p.outline)
            .child(div().w(px(196.)).min_w(px(0.)).flex().items_center().child(track_info))
            .child(div().flex_1().min_w(px(0.)).flex().justify_center().child(transport))
            .child(
                div()
                    .w(px(286.))
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        div()
                            .id("btn-mute")
                            .size(px(30.))
                            .rounded(px(p.radius_sm))
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(p.surface)
                            .hover(|style| style.bg(p.surface_hover))
                            .cursor_pointer()
                            .child(icons::icon(
                                if self.muted {
                                    Icon::VolumeMute
                                } else {
                                    Icon::VolumeHigh
                                },
                                16.0,
                                if self.muted { p.danger } else { p.secondary },
                            ))
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_mute(cx))),
                    )
                    .child(volume_bar)
                    .child(
                        div()
                            .w(px(30.))
                            .text_size(px(10.5))
                            .text_color(p.dim)
                            .child(format!("{}%", self.volume)),
                    )
                    .child(
                        div()
                            .id("device-button")
                            .h(px(34.))
                            .max_w(px(112.))
                            .px(px(9.))
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .rounded(px(p.radius_sm))
                            .bg(p.surface)
                            .border_1()
                            .border_color(p.outline)
                            .hover(|style| style.bg(p.surface_hover))
                            .cursor_pointer()
                            .text_size(px(11.))
                            .text_color(p.secondary)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.device_menu_open = !this.device_menu_open;
                                if this.device_menu_open {
                                    this.refresh_devices(cx);
                                }
                                cx.notify();
                            }))
                            .child(icons::icon(Icon::Disc, 14.0, p.secondary))
                            .child(
                                div()
                                    .text_ellipsis()
                                    .child(device_label),
                            ),
                    ),
            );

        let mut outer = div().relative().flex_none().child(footer_inner);
        if let Some(menu) = device_menu {
            outer = outer.child(menu);
        }
        outer.into_any_element()
    }

    fn drawer(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let themes = &self.themes;
        let theme_hashes = &self.theme_hashes;
        let snippets = &self.snippets;
        let selected_theme = &self.selected_theme;
        let enabled = &self.enabled_snippets;
        let local = &self.local;

        let theme_cards: Vec<AnyElement> = themes
            .iter()
            .map(|theme| {
                let active = theme.name == *selected_theme;
                let preview = theme_hashes
                    .iter()
                    .find(|(name, _)| name == &theme.name)
                    .map(|(_, palette)| *palette)
                    .unwrap_or(p);
                let name = theme.name.clone();
                div()
                    .id(format!("theme-card-{}", theme.name))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .p(px(10.))
                    .rounded(px(p.radius_sm))
                    .bg(if active { p.surface } else { p.panel })
                    .border_1()
                    .border_color(if active { p.accent } else { p.outline })
                    .hover(|style| style.bg(p.surface_hover))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select_theme(name.clone(), cx);
                    }))
                    .child(
                        div()
                            .w_full()
                            .h(px(56.))
                            .rounded(px(preview.radius_sm.min(6.)))
                            .bg(preview.bg)
                            .border_1()
                            .border_color(preview.outline)
                            .flex()
                            .overflow_hidden()
                            .child(
                                div()
                                    .w(px(28.))
                                    .h_full()
                                    .bg(preview.panel)
                                    .border_r_1()
                                    .border_color(preview.outline)
                                    .flex()
                                    .flex_col()
                                    .items_center()
                                    .pt(px(8.))
                                    .gap(px(5.))
                                    .child(
                                        div()
                                            .size(px(10.))
                                            .rounded_full()
                                            .bg(preview.accent),
                                    )
                                    .child(div().w(px(14.)).h(px(3.)).bg(preview.secondary)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap(px(5.))
                                    .p(px(8.))
                                    .child(
                                        div()
                                            .w(px(54.))
                                            .h(px(7.))
                                            .rounded(px(2.))
                                            .bg(preview.text.opacity(0.85)),
                                    )
                                    .child(
                                        div()
                                            .w(px(38.))
                                            .h(px(4.))
                                            .rounded(px(2.))
                                            .bg(preview.dim),
                                    )
                                    .child(
                                        div()
                                            .w(px(60.))
                                            .h(px(12.))
                                            .rounded(px(3.))
                                            .bg(preview.accent),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex_1()
                                    .text_size(px(12.))
                                    .font_weight(if active {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .text_ellipsis()
                                    .child(theme.name.clone()),
                            )
                            .when(active, |el| {
                                el.child(icons::icon(Icon::Check, 14.0, p.accent))
                            }),
                    )
                    .into_any_element()
            })
            .collect();

        let snippet_rows: Vec<AnyElement> = if snippets.is_empty() {
            vec![div()
                .text_size(px(12.))
                .text_color(p.dim)
                .child("No snippets found in ~/.config/spruce/snippets.")
                .into_any_element()]
        } else {
            snippets
                .iter()
                .map(|snippet| {
                    let on = enabled.contains(&snippet.name);
                    let name = snippet.name.clone();
                    div()
                        .id(format!("snippet-{}", snippet.name))
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(10.))
                        .px(px(10.))
                        .py(px(9.))
                        .rounded(px(p.radius_sm))
                        .bg(p.surface)
                        .hover(|style| style.bg(p.surface_hover))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.toggle_snippet(name.clone(), cx);
                        }))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(p.text)
                                .child(snippet.name.clone()),
                        )
                        .child(
                            div()
                                .w(px(34.))
                                .h(px(18.))
                                .p(px(2.))
                                .rounded_full()
                                .bg(if on { p.accent } else { p.surface_active })
                                .flex()
                                .items_center()
                                .when(on, |el| el.justify_end())
                                .child(
                                    div()
                                        .size(px(14.))
                                        .rounded_full()
                                        .bg(if on { p.on_accent } else { p.secondary }),
                                ),
                        )
                        .into_any_element()
                })
                .collect()
        };

        let local_color = if local.running {
            p.accent
        } else if local.pairing {
            p.warning
        } else if local.error.is_some() {
            p.danger
        } else {
            p.dim
        };
        let local_message = if local.running {
            "Ready. The Spruce device is available in Spotify Connect and used for playback."
        } else if local.pairing {
            "Pair once: in the Spotify app open Connect → Devices → Spruce, then return here."
        } else if local.starting {
            "Starting the embedded Soloist player…"
        } else if let Some(error) = &local.error {
            error.as_str()
        } else {
            "Local playback is idle. Sign in to start Soloist."
        };

        let soloist_hint = "Paste a spak_ key to authenticate the embedded Soloist player. \
                             The key is stored with 0600 permissions in ~/.config/spruce/soloist-key.";

        let account = self
            .profile
            .as_ref()
            .map(|profile| (profile.name().to_string(), profile.email.clone()))
            .unwrap_or_else(|| ("Spotify".to_string(), String::new()));

        let drawer_body = div()
            .flex_1()
            .min_h(px(0.))
            .id("drawer-scroll")
            .overflow_y_scroll()
            .p(px(18.))
            .flex()
            .flex_col()
            .gap(px(20.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        div()
                            .text_size(px(10.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.accent)
                            .child("APPEARANCE"),
                    )
                    .child(
                        div()
                            .text_size(px(16.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Themes"),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(p.dim)
                            .child("CSS variables are read from ~/.config/spruce/themes/*.css"),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .children(theme_cards),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .id("open-themes-folder")
                            .px(px(10.))
                            .py(px(7.))
                            .rounded(px(p.radius_sm))
                            .bg(p.surface)
                            .border_1()
                            .border_color(p.outline)
                            .hover(|style| style.bg(p.surface_hover))
                            .cursor_pointer()
                            .text_size(px(11.5))
                            .text_color(p.secondary)
                            .child("Open themes folder")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.open_css_folder("themes", cx);
                            })),
                    )
                    .child(
                        div()
                            .id("reload-css")
                            .px(px(10.))
                            .py(px(7.))
                            .rounded(px(p.radius_sm))
                            .bg(p.surface)
                            .border_1()
                            .border_color(p.outline)
                            .hover(|style| style.bg(p.surface_hover))
                            .cursor_pointer()
                            .text_size(px(11.5))
                            .text_color(p.secondary)
                            .child("Reload CSS")
                            .on_click(cx.listener(|this, _, _, cx| this.reload_css(cx))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Snippets"),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(p.dim)
                            .child("Small CSS add-ons applied on top of the selected theme."),
                    ),
            )
            .child(div().flex().flex_col().gap(px(6.)).children(snippet_rows))
            .child(
                div()
                    .id("open-snippets-folder")
                    .self_start()
                    .px(px(10.))
                    .py(px(7.))
                    .rounded(px(p.radius_sm))
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.outline)
                    .hover(|style| style.bg(p.surface_hover))
                    .cursor_pointer()
                    .text_size(px(11.5))
                    .text_color(p.secondary)
                    .child("Open snippets folder")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.open_css_folder("snippets", cx);
                    })),
            )
            .child(div().w_full().h(px(1.)).bg(p.outline))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        div()
                            .text_size(px(10.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.accent)
                            .child("CONTENT"),
                    )
                    .child(
                        div()
                            .text_size(px(16.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Home & navigation"),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(p.dim)
                            .child("Choose which discovery sections appear in Spruce."),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(self.toggle_row(
                        "toggle-recommendations",
                        "Show recommendations",
                        "Recommended playlists on Home and in the sidebar.",
                        self.show_recommendations,
                        cx,
                        |this, cx| this.toggle_show_recommendations(cx),
                    ))
                    .child(self.toggle_row(
                        "toggle-favourites",
                        "Show favourite artists",
                        "Favourite artists on Home and in the sidebar.",
                        self.show_favourites,
                        cx,
                        |this, cx| this.toggle_show_favourites(cx),
                    )),
            )
            .child(div().w_full().h(px(1.)).bg(p.outline))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Local playback (Soloist)"),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(div().size(px(8.)).rounded_full().bg(local_color))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_size(px(12.))
                                            .text_color(p.text)
                                            .child(if local.running {
                                                "Ready on this computer"
                                            } else if local.pairing {
                                                "Waiting for pairing"
                                            } else if local.starting {
                                                "Starting…"
                                            } else {
                                                "Not running"
                                            }),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.))
                                            .text_color(p.dim)
                                            .line_height(px(16.))
                                            .child(local_message.to_string()),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(p.dim)
                            .line_height(px(16.))
                            .child(soloist_hint),
                    )
                    .child(self.soloist_key_input.clone())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .id("save-soloist-key")
                                    .px(px(12.))
                                    .py(px(8.))
                                    .rounded(px(p.radius_sm))
                                    .bg(p.accent)
                                    .hover(|style| style.bg(p.accent_hover))
                                    .cursor_pointer()
                                    .text_color(p.on_accent)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_size(px(12.))
                                    .child("Save key & restart")
                                    .on_click(cx.listener(|this, _, _, cx| this.save_soloist_key(cx))),
                            )
                            .when(!local.running && !local.starting && !local.pairing, |el| {
                                el.child(
                                    div()
                                        .id("start-local-player")
                                        .px(px(12.))
                                        .py(px(8.))
                                        .rounded(px(p.radius_sm))
                                        .bg(p.surface)
                                        .border_1()
                                        .border_color(p.outline)
                                        .hover(|style| style.bg(p.surface_hover))
                                        .cursor_pointer()
                                        .text_size(px(12.))
                                        .text_color(p.secondary)
                                        .child("Start player")
                                        .on_click(cx.listener(|this, _, _, cx| this.start_local(cx))),
                                )
                            }),
                    ),
            )
            .child(div().w_full().h(px(1.)).bg(p.outline))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Account"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(account.0),
                            )
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(p.dim)
                                    .child(if account.1.is_empty() {
                                        "Spotify account".to_string()
                                    } else {
                                        account.1
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(p.dim)
                            .child(format!(
                                "Redirect URI: {}",
                                crate::backend::core::REDIRECT_URI
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .id("drawer-refresh")
                                    .px(px(12.))
                                    .py(px(8.))
                                    .rounded(px(p.radius_sm))
                                    .bg(p.surface)
                                    .border_1()
                                    .border_color(p.outline)
                                    .hover(|style| style.bg(p.surface_hover))
                                    .cursor_pointer()
                                    .text_size(px(12.))
                                    .text_color(p.secondary)
                                    .child("Refresh library")
                                    .on_click(cx.listener(|this, _, _, cx| this.refresh_home(cx))),
                            )
                            .child(
                                div()
                                    .id("drawer-signout")
                                    .px(px(12.))
                                    .py(px(8.))
                                    .rounded(px(p.radius_sm))
                                    .bg(p.danger.opacity(0.14))
                                    .border_1()
                                    .border_color(p.danger.opacity(0.4))
                                    .hover(|style| style.bg(p.danger.opacity(0.22)))
                                    .cursor_pointer()
                                    .text_size(px(12.))
                                    .text_color(p.danger)
                                    .child("Sign out")
                                    .on_click(cx.listener(|this, _, _, cx| this.sign_out(cx))),
                            ),
                    ),
            );

        let panel = div()
            .id("theme-drawer")
            .absolute()
            .top(px(0.))
            .right(px(0.))
            .bottom(px(0.))
            .w(px(420.))
            .bg(p.bg_elevated)
            .border_l_1()
            .border_color(p.outline)
            .shadow_lg()
            .flex()
            .flex_col()
            .child(
                div()
                    .h(px(60.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(18.))
                    .border_b_1()
                    .border_color(p.outline)
                    .child(
                        div()
                            .text_size(px(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Settings"),
                    )
                    .child(
                        div()
                            .id("close-drawer")
                            .size(px(30.))
                            .rounded(px(p.radius_sm))
                            .bg(p.surface)
                            .hover(|style| style.bg(p.surface_hover))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icons::icon(Icon::Close, 15.0, p.secondary))
                            .on_click(cx.listener(|this, _, _, cx| this.close_drawer(cx))),
                    ),
            )
            .child(drawer_body);

        let os = self.drawer_seq;
        div()
            .absolute()
            .top(px(0.))
            .left(px(0.))
            .right(px(0.))
            .bottom(px(0.))
            .child(
                div()
                    .id(format!("drawer-backdrop-{}", os))
                    .absolute()
                    .top(px(0.))
                    .left(px(0.))
                    .right(px(420.))
                    .bottom(px(0.))
                    .bg(rgba(0x00000080))
                    .on_click(cx.listener(|this, _, _, cx| this.close_drawer(cx))),
            )
            .child(
                panel
                    .with_animation(
                        format!("drawer-in-{}", os),
                        Animation::new(Duration::from_millis(240))
                            .with_max_fps(60.0)
                            .with_easing(ease_out_quint()),
                        |el, delta| el.opacity(delta).ml(px((1.0 - delta) * 36.0)),
                    ),
            )
            .into_any_element()
    }

    fn toast_view(&self) -> Option<AnyElement> {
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

    fn shell_view(&mut self, cx: &mut Context<Self>) -> AnyElement {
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

impl Drop for SpruceApp {
    fn drop(&mut self) {
        let snapshot = self.cache_snapshot();
        self.backend.save_cache(&snapshot);
    }
}

impl Render for SpruceApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        div()
            .size_full()
            .relative()
            .bg(p.bg)
            .text_color(p.text)
            .font_family(p.font())
            .child(if self.auth_logged_in {
                self.shell_view(cx)
            } else {
                self.login_view(cx)
            })
    }
}

fn time_greeting() -> &'static str {
    // SAFETY: `localtime_r` only writes into the provided `tm` buffer and we
    // check the returned pointer before reading it.
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&now, &mut tm).is_null() {
            return "Good evening";
        }
        match tm.tm_hour {
            5..=11 => "Good morning",
            12..=17 => "Good afternoon",
            _ => "Good evening",
        }
    }
}

fn cover_image(url: Option<&str>, seed: &str, size_px: f32, p: Palette) -> AnyElement {
    let url = url.map(str::trim).filter(|url| !url.is_empty());
    let Some(url) = url else {
        return cover(seed, size_px, p).into_any_element();
    };
    let fallback_seed = seed.to_string();
    let loading_seed = seed.to_string();
    div()
        .size(px(size_px))
        .flex_none()
        .rounded(px(p.radius_sm))
        .overflow_hidden()
        .child(
            img(url.to_string())
                .size(px(size_px))
                .rounded(px(p.radius_sm))
                .object_fit(ObjectFit::Cover)
                .with_loading(move || cover(&loading_seed, size_px, p).into_any_element())
                .with_fallback(move || cover(&fallback_seed, size_px, p).into_any_element()),
        )
        .into_any_element()
}

fn cover_images(
    images: &[Image],
    preferred: usize,
    seed: &str,
    size_px: f32,
    p: Palette,
) -> AnyElement {
    let url = pick_image(images, preferred);
    cover_image(url.as_deref(), seed, size_px, p)
}

fn menu_dots(p: Palette) -> gpui::Svg {
    icons::icon(Icon::MoreHorizontal, 16.0, p.secondary)
}

fn equalizer(p: Palette) -> Div {
    div()
        .flex()
        .items_end()
        .gap(px(2.))
        .h(px(12.))
        .child(div().w(px(2.5)).h(px(7.)).rounded(px(1.)).bg(p.accent))
        .child(div().w(px(2.5)).h(px(11.)).rounded(px(1.)).bg(p.accent))
        .child(div().w(px(2.5)).h(px(8.)).rounded(px(1.)).bg(p.accent))
}

fn track_cover(track: &Track, size_px: f32, p: Palette) -> AnyElement {
    let url = track
        .album
        .as_ref()
        .and_then(|album| pick_image(&album.images, 1));
    cover_image(url.as_deref(), &track.name, size_px, p)
}

fn cover_images_fill(
    images: &[Image],
    preferred: usize,
    seed: &str,
    p: Palette,
) -> AnyElement {
    let url = pick_image(images, preferred);
    let Some(url) = url.map(|url| url.trim().to_string()).filter(|url| !url.is_empty()) else {
        return cover_fill(seed, p).into_any_element();
    };
    let fallback_seed = seed.to_string();
    let loading_seed = seed.to_string();
    div()
        .size_full()
        .child(
            img(url)
                .size_full()
                .object_fit(ObjectFit::Cover)
                .with_loading(move || cover_fill(&loading_seed, p).into_any_element())
                .with_fallback(move || cover_fill(&fallback_seed, p).into_any_element()),
        )
        .into_any_element()
}

fn cover_fill(seed: &str, p: Palette) -> Div {
    let hash = seed_hash(seed);
    let r = ((hash >> 16) & 0xff) as f32 / 255.0;
    let g = ((hash >> 8) & 0xff) as f32 / 255.0;
    let b = (hash & 0xff) as f32 / 255.0;
    let raw = Rgba {
        r: 0.25 + r * 0.45,
        g: 0.25 + g * 0.45,
        b: 0.25 + b * 0.45,
        a: 1.0,
    };
    let start = mix(raw, p.accent, 0.25);
    let end = mix(raw, p.bg, 0.45);
    let initial = seed
        .chars()
        .find(|c| c.is_alphanumeric())
        .unwrap_or('S')
        .to_uppercase()
        .to_string();
    div()
        .size_full()
        .rounded(px(p.radius_sm))
        .bg(linear_gradient(
            135.,
            linear_color_stop(start, 0.0),
            linear_color_stop(end, 1.0),
        ))
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .text_size(px(42.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgba(0xffffffff))
                .child(initial),
        )
}

fn cover(seed: &str, size_px: f32, p: Palette) -> Div {
    let hash = seed_hash(seed);
    let r = ((hash >> 16) & 0xff) as f32 / 255.0;
    let g = ((hash >> 8) & 0xff) as f32 / 255.0;
    let b = (hash & 0xff) as f32 / 255.0;
    let raw = Rgba {
        r: 0.25 + r * 0.45,
        g: 0.25 + g * 0.45,
        b: 0.25 + b * 0.45,
        a: 1.0,
    };
    let start = mix(raw, p.accent, 0.25);
    let end = mix(raw, p.bg, 0.45);
    let initial = seed
        .chars()
        .find(|c| c.is_alphanumeric())
        .unwrap_or('S')
        .to_uppercase()
        .to_string();
    div()
        .size(px(size_px))
        .flex_none()
        .rounded(px(p.radius_sm))
        .bg(linear_gradient(
            135.,
            linear_color_stop(start, 0.0),
            linear_color_stop(end, 1.0),
        ))
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .text_size(px(size_px * 0.34))
                .font_weight(FontWeight::BOLD)
                .text_color(rgba(0xffffffff))
                .child(initial),
        )
}

fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    Rgba {
        r: a.r * (1.0 - t) + b.r * t,
        g: a.g * (1.0 - t) + b.g * t,
        b: a.b * (1.0 - t) + b.b * t,
        a: a.a * (1.0 - t) + b.a * t,
    }
}

fn seed_hash(text: &str) -> u32 {
    let mut hash: u32 = 2166136261;
    for byte in text.bytes() {
        hash ^= byte as u32;
        hash = hash.wrapping_mul(16777619);
    }
    hash
}

fn format_duration(ms: u64) -> String {
    let total_seconds = ms / 1000;
    let minutes = total_seconds / 60;
    let seconds = total_seconds % 60;
    format!("{minutes}:{seconds:02}")
}


fn devices_empty(devices: &[Device], local: &LocalStatus) -> bool {
    devices.is_empty() && !(local.running || local.starting || local.pairing)
}
