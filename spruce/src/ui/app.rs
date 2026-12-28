use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    actions, anchored, canvas, deferred, div, ease_in_out, ease_out_quint, linear_color_stop,
    linear_gradient, point, prelude::*, px, quad, rgba, size, transparent_black, Anchor, AnyElement,
    Animation, AnimationExt as _, Bounds, ClickEvent, ClipboardItem, Context, DispatchPhase, Entity,
    FontWeight, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, Point, Render, Subscription, Window,
};
use serde_json::{json, Value};

use crate::backend::{
    dedupe_tracks, mpris::{MprisCommand, MprisService, MprisState},
    pick_image, Artist, Backend, CacheData, CssFile, DetailData, Device, LocalStatus,
    BackendError, BackendResult, Playback, Playlist, Profile, QueueData, SearchResults, Track,
    LIKED_CONTEXT,
};
use crate::ui::icons::{self, Icon};
use crate::ui::input::{InputEvent, TextInput};
use crate::ui::theme::Palette;

actions!(spruce, [TogglePlayPause]);

mod auth;
mod components;
mod library;
mod mpris_sync;
mod navigation;
mod playback;
mod playback_sync;
mod queue;
mod settings;
mod state;
mod tasks;
mod transport;
mod views;

use components::volume_from_fraction;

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
    queue_epoch: tasks::RequestGeneration,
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
    playback_epoch: tasks::RequestGeneration,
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
    transport_sync_seq: tasks::RequestGeneration,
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
    restore_guard_cancel: tasks::CancelToken,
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
            queue_epoch: tasks::RequestGeneration::default(),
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
            playback_epoch: tasks::RequestGeneration::default(),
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
            transport_sync_seq: tasks::RequestGeneration::default(),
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
            restore_guard_cancel: tasks::CancelToken::default(),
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
