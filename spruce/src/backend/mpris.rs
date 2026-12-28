//! MPRIS2 D-Bus media player service for Spruce.
//!
//! This module exposes `org.mpris.MediaPlayer2.spruce` on the session bus at
//! `/org/mpris/MediaPlayer2`, implementing both
//! `org.mpris.MediaPlayer2` and `org.mpris.MediaPlayer2.Player`.
//!
//! # Wiring in the app
//!
//! ```ignore
//! // Create once during app initialisation. `start()` returns immediately;
//! // the D-Bus connection is built on a background thread.
//! let mpris = backend::mpris::MprisService::start();
//!
//! // Whenever playback/track state changes, push a snapshot:
//! mpris.update(backend::mpris::MprisState {
//!     track_id: track.id.clone(),
//!     track_uri: track.uri.clone(),
//!     title: track.name.clone(),
//!     artists: track.artists.iter().map(|a| a.name.clone()).collect(),
//!     album: track.album.as_ref().map(|a| a.name.clone()).unwrap_or_default(),
//!     art_url: /* album image url */ String::new(),
//!     duration_ms: track.duration_ms,
//!     position_ms: playback.progress_ms,
//!     is_playing: playback.is_playing,
//!     shuffle: playback.shuffle_state,
//!     repeat: playback.repeat_state.clone(), // "off" / "context" / "track"
//!     volume: 1.0,                           // 0.0..=1.0
//!     ..Default::default()
//! });
//!
//! // On every GPUI tick (or timer), drain commands sent by MPRIS clients:
//! for command in mpris.drain_commands() {
//!     match command {
//!         backend::mpris::MprisCommand::Play => { /* ... */ }
//!         backend::mpris::MprisCommand::Pause => { /* ... */ }
//!         backend::mpris::MprisCommand::PlayPause => { /* ... */ }
//!         backend::mpris::MprisCommand::Next => { /* ... */ }
//!         backend::mpris::MprisCommand::Previous => { /* ... */ }
//!         backend::mpris::MprisCommand::Stop => { /* ... */ }
//!         backend::mpris::MprisCommand::SeekOffset(us) => { /* relative seek */ }
//!         backend::mpris::MprisCommand::SetPosition(id, ms) => { /* ... */ }
//!         backend::mpris::MprisCommand::SetShuffle(v) => { /* ... */ }
//!         backend::mpris::MprisCommand::SetRepeat(r) => { /* "off"/"context"/"track" */ }
//!         backend::mpris::MprisCommand::SetVolume(v) => { /* 0.0..=1.0 */ }
//!         backend::mpris::MprisCommand::OpenUri(uri) => { /* ... */ }
//!         backend::mpris::MprisCommand::Raise => { /* focus window */ }
//!         backend::mpris::MprisCommand::Quit => { /* optional */ }
//!     }
//! }
//!
//! // After applying a seek locally, tell MPRIS clients the new position:
//! mpris.emit_seeked(new_position_ms);
//! ```

#![allow(clippy::too_many_arguments)]

use std::borrow::Cow;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, Weak};

use sha2::{Digest, Sha256};
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

pub const MPRIS_BUS_NAME: &str = "org.mpris.MediaPlayer2.spruce";
pub const MPRIS_PATH: &str = "/org/mpris/MediaPlayer2";
#[allow(dead_code)]
pub const MPRIS_ROOT_INTERFACE: &str = "org.mpris.MediaPlayer2";
pub const MPRIS_PLAYER_INTERFACE: &str = "org.mpris.MediaPlayer2.Player";
pub const MPRIS_NO_TRACK_PATH: &str = "/org/mpris/MediaPlayer2/TrackList/NoTrack";

/// Snapshot of the state Spruce wants to expose over MPRIS.
///
/// `repeat` uses Spruce/Spotify's internal values (`"off"`, `"context"`,
/// `"track"`); it is translated to MPRIS's `LoopStatus` (`"None"`, `"Playlist"`,
/// `"Track"`) on the wire. `volume` is normalised to `0.0..=1.0`.
#[derive(Clone, Debug, PartialEq)]
pub struct MprisState {
    /// Spotify track id (used to build `mpris:trackid`).
    pub track_id: String,
    /// Spotify track URI (exposed as `xesam:url`).
    pub track_uri: String,
    pub title: String,
    pub artists: Vec<String>,
    pub album: String,
    pub art_url: String,
    pub duration_ms: u64,
    pub position_ms: u64,
    pub is_playing: bool,
    pub shuffle: bool,
    /// `"off"`, `"context"`, or `"track"`.
    pub repeat: String,
    /// Playback volume in `0.0..=1.0`.
    pub volume: f64,
    pub can_go_next: bool,
    pub can_go_previous: bool,
    pub can_play: bool,
    pub can_pause: bool,
    pub can_seek: bool,
    pub can_control: bool,
}

impl Default for MprisState {
    fn default() -> Self {
        Self {
            track_id: String::new(),
            track_uri: String::new(),
            title: String::new(),
            artists: Vec::new(),
            album: String::new(),
            art_url: String::new(),
            duration_ms: 0,
            position_ms: 0,
            is_playing: false,
            shuffle: false,
            repeat: "off".to_string(),
            volume: 1.0,
            can_go_next: true,
            can_go_previous: true,
            can_play: true,
            can_pause: true,
            can_seek: true,
            can_control: true,
        }
    }
}

/// Commands sent by MPRIS clients, drained from the GPUI thread with
/// [`MprisService::drain_commands`].
#[derive(Clone, Debug, PartialEq)]
pub enum MprisCommand {
    Play,
    Pause,
    PlayPause,
    Next,
    Previous,
    Stop,
    /// Relative seek in microseconds (may be negative).
    SeekOffset(i64),
    /// Absolute seek: `(track_id, position_ms)`.
    SetPosition(String, u64),
    SetShuffle(bool),
    /// Internal repeat value: `"off"`, `"context"`, or `"track"`.
    SetRepeat(String),
    /// Volume in `0.0..=1.0`.
    SetVolume(f64),
    OpenUri(String),
    Raise,
    Quit,
}

impl MprisCommand {
    /// Convenience constructor for a relative seek expressed in milliseconds.
    #[allow(dead_code)]
    pub fn seek_offset_ms(offset_ms: i64) -> Self {
        Self::SeekOffset(offset_ms.saturating_mul(1000))
    }
}

enum MprisEvent {
    PropertiesChanged(HashMap<&'static str, OwnedValue>),
    Seeked(i64),
}

struct Inner {
    state: Mutex<MprisState>,
    commands_tx: Sender<MprisCommand>,
    commands_rx: Mutex<Receiver<MprisCommand>>,
    events_tx: Sender<MprisEvent>,
    ready: AtomicBool,
}

impl Inner {
    fn send_command(&self, command: MprisCommand) {
        let _ = self.commands_tx.send(command);
    }
}

fn lock_state(inner: &Inner) -> MutexGuard<'_, MprisState> {
    inner
        .state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Handle to the MPRIS service. Cheap to clone; all clones share the same
/// state and command queue.
#[derive(Clone)]
pub struct MprisService {
    inner: Arc<Inner>,
}

impl Default for MprisService {
    fn default() -> Self {
        Self::start()
    }
}

impl MprisService {
    /// Start the MPRIS2 service. This returns immediately; the session bus
    /// connection is established on a background thread. If no session bus is
    /// available the service is simply unavailable and a warning is logged.
    pub fn start() -> Self {
        let (events_tx, events_rx) = mpsc::channel::<MprisEvent>();
        let (commands_tx, commands_rx) = mpsc::channel::<MprisCommand>();
        let inner = Arc::new(Inner {
            state: Mutex::new(MprisState::default()),
            commands_tx,
            commands_rx: Mutex::new(commands_rx),
            events_tx,
            ready: AtomicBool::new(false),
        });
        let weak = Arc::downgrade(&inner);
        let service = Self { inner };

        if let Err(error) = std::thread::Builder::new()
            .name("spruce-mpris".to_string())
            .spawn(move || run_service(weak, events_rx))
        {
            log::warn!("Failed to spawn MPRIS service thread: {error}");
        }

        service
    }

    /// Alias for [`MprisService::start`].
    #[allow(dead_code)]
    pub fn new() -> Self {
        Self::start()
    }

    /// Whether the D-Bus name and object have been successfully registered.
    #[allow(dead_code)]
    pub fn is_ready(&self) -> bool {
        self.inner.ready.load(Ordering::Relaxed)
    }

    /// Push a full playback state snapshot. Only changed MPRIS player
    /// properties are emitted via `PropertiesChanged`; position-only changes
    /// do not emit a property change (use [`MprisService::emit_seeked`] after a
    /// seek).
    pub fn update(&self, state: MprisState) {
        let new_state = normalize_state(state);
        let changed = {
            let mut current = lock_state(&self.inner);
            if *current == new_state {
                return;
            }
            let changed = diff_properties(&current, &new_state);
            *current = new_state;
            changed
        };

        if !changed.is_empty() {
            let _ = self
                .inner
                .events_tx
                .send(MprisEvent::PropertiesChanged(changed));
        }
    }

    /// Current stored state.
    #[allow(dead_code)]
    pub fn state(&self) -> MprisState {
        lock_state(&self.inner).clone()
    }

    /// Drain all queued commands from MPRIS clients. Call this from the GPUI
    /// tick loop.
    pub fn drain_commands(&self) -> Vec<MprisCommand> {
        let receiver = self
            .inner
            .commands_rx
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        receiver.try_iter().collect()
    }

    /// Update the optimistic position and emit the MPRIS `Seeked` signal.
    /// Call after applying a local seek.
    pub fn emit_seeked(&self, position_ms: u64) {
        let position_us = position_ms_to_us(position_ms);
        {
            let mut state = lock_state(&self.inner);
            state.position_ms = position_ms;
        }
        let _ = self.inner.events_tx.send(MprisEvent::Seeked(position_us));
    }
}

fn run_service(inner: Weak<Inner>, event_rx: Receiver<MprisEvent>) {
    let root = RootInterface {
        inner: inner.clone(),
    };
    let player = PlayerInterface {
        inner: inner.clone(),
    };

    let connection = (|| -> zbus::Result<zbus::blocking::Connection> {
        let builder = zbus::blocking::connection::Builder::session()?
            .name(MPRIS_BUS_NAME)?
            .serve_at(MPRIS_PATH, root)?
            .serve_at(MPRIS_PATH, player)?;
        builder.build()
    })();

    let connection = match connection {
        Ok(connection) => connection,
        Err(error) => {
            log::warn!("MPRIS service unavailable: {error}");
            return;
        }
    };

    if let Some(inner) = inner.upgrade() {
        inner.ready.store(true, Ordering::Relaxed);
    }

    for event in event_rx {
        let result = match event {
            MprisEvent::PropertiesChanged(changed) => {
                emit_properties_changed(&connection, changed)
            }
            MprisEvent::Seeked(position_us) => emit_seeked_signal(&connection, position_us),
        };
        if let Err(error) = result {
            log::warn!("Failed to emit MPRIS signal: {error}");
        }
    }
}

fn emit_properties_changed(
    connection: &zbus::blocking::Connection,
    changed: HashMap<&'static str, OwnedValue>,
) -> zbus::Result<()> {
    let mut values: HashMap<&str, Value<'_>> = HashMap::with_capacity(changed.len());
    for (name, value) in &changed {
        values.insert(*name, Value::try_from(value)?);
    }

    let emitter = zbus::object_server::SignalEmitter::new(connection.inner(), MPRIS_PATH)?;
    zbus::block_on(zbus::fdo::Properties::properties_changed(
        &emitter,
        zbus::names::InterfaceName::from_static_str_unchecked(MPRIS_PLAYER_INTERFACE),
        values,
        Cow::Borrowed(&[]),
    ))
}

fn emit_seeked_signal(
    connection: &zbus::blocking::Connection,
    position_us: i64,
) -> zbus::Result<()> {
    connection.emit_signal(
        None::<()>,
        MPRIS_PATH,
        MPRIS_PLAYER_INTERFACE,
        "Seeked",
        &position_us,
    )
}

struct RootInterface {
    inner: Weak<Inner>,
}

impl RootInterface {
    fn send(&self, command: MprisCommand) {
        if let Some(inner) = self.inner.upgrade() {
            inner.send_command(command);
        }
    }
}

#[zbus::interface(name = "org.mpris.MediaPlayer2")]
impl RootInterface {
    #[zbus(property)]
    fn identity(&self) -> String {
        "Spruce".to_string()
    }

    #[zbus(property)]
    fn desktop_entry(&self) -> String {
        "spruce".to_string()
    }

    #[zbus(property)]
    fn can_quit(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn can_raise(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn has_track_list(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn supported_uri_schemes(&self) -> Vec<String> {
        vec!["spotify".to_string()]
    }

    #[zbus(property)]
    fn supported_mime_types(&self) -> Vec<String> {
        Vec::new()
    }

    #[zbus(property)]
    fn can_set_fullscreen(&self) -> bool {
        false
    }

    fn raise(&self) {
        self.send(MprisCommand::Raise);
    }

    fn quit(&self) {
        self.send(MprisCommand::Quit);
    }
}

struct PlayerInterface {
    inner: Weak<Inner>,
}

impl PlayerInterface {
    fn send(&self, command: MprisCommand) {
        if let Some(inner) = self.inner.upgrade() {
            inner.send_command(command);
        }
    }

    fn state(&self) -> MprisState {
        self.inner
            .upgrade()
            .map(|inner| lock_state(&inner).clone())
            .unwrap_or_default()
    }

    fn update_optimistic_state(&self, update: impl FnOnce(&mut MprisState)) {
        if let Some(inner) = self.inner.upgrade() {
            let mut state = lock_state(&inner);
            update(&mut state);
        }
    }
}

#[zbus::interface(name = "org.mpris.MediaPlayer2.Player")]
impl PlayerInterface {
    fn play(&self) -> zbus::fdo::Result<()> {
        self.send(MprisCommand::Play);
        Ok(())
    }

    fn pause(&self) -> zbus::fdo::Result<()> {
        self.send(MprisCommand::Pause);
        Ok(())
    }

    fn play_pause(&self) -> zbus::fdo::Result<()> {
        self.send(MprisCommand::PlayPause);
        Ok(())
    }

    fn stop(&self) -> zbus::fdo::Result<()> {
        self.send(MprisCommand::Stop);
        Ok(())
    }

    fn next(&self) -> zbus::fdo::Result<()> {
        self.send(MprisCommand::Next);
        Ok(())
    }

    fn previous(&self) -> zbus::fdo::Result<()> {
        self.send(MprisCommand::Previous);
        Ok(())
    }

    fn seek(&self, offset_us: i64) -> zbus::fdo::Result<()> {
        if offset_us == 0 {
            return Ok(());
        }
        self.send(MprisCommand::SeekOffset(offset_us));
        if let Some(inner) = self.inner.upgrade() {
            let mut state = lock_state(&inner);
            let current_us = position_ms_to_us(state.position_ms);
            let target_us = clamp_position_us(&state, current_us.saturating_add(offset_us));
            state.position_ms = position_us_to_ms(target_us);
            let _ = inner.events_tx.send(MprisEvent::Seeked(target_us));
        }
        Ok(())
    }

    fn set_position(
        &self,
        track_id: OwnedObjectPath,
        position_us: i64,
    ) -> zbus::fdo::Result<()> {
        let Some(inner) = self.inner.upgrade() else {
            return Ok(());
        };
        let mut state = lock_state(&inner);
        if !has_track(&state) || track_id.as_str() != track_path_for_state(&state) {
            return Ok(());
        }
        let target_us = clamp_position_us(&state, position_us.max(0));
        let target_ms = position_us_to_ms(target_us);
        state.position_ms = target_ms;
        let raw_track_id = state.track_id.clone();
        let _ = inner.commands_tx.send(MprisCommand::SetPosition(
            raw_track_id,
            target_ms,
        ));
        let _ = inner.events_tx.send(MprisEvent::Seeked(target_us));
        Ok(())
    }

    fn open_uri(&self, uri: String) -> zbus::fdo::Result<()> {
        self.send(MprisCommand::OpenUri(uri));
        Ok(())
    }

    #[zbus(property)]
    fn playback_status(&self) -> String {
        playback_status(&self.state()).to_string()
    }

    #[zbus(property)]
    fn loop_status(&self) -> String {
        repeat_to_loop_status(&self.state().repeat).to_string()
    }

    #[zbus(property)]
    fn set_loop_status(&self, status: String) -> zbus::fdo::Result<()> {
        let repeat = loop_status_to_repeat(&status).ok_or_else(|| {
            zbus::fdo::Error::InvalidArgs(format!("Invalid LoopStatus value: {status}"))
        })?;
        self.update_optimistic_state(|state| state.repeat = repeat.to_string());
        self.send(MprisCommand::SetRepeat(repeat.to_string()));
        Ok(())
    }

    #[zbus(property)]
    fn rate(&self) -> f64 {
        1.0
    }

    #[zbus(property)]
    fn shuffle(&self) -> bool {
        self.state().shuffle
    }

    #[zbus(property)]
    fn set_shuffle(&self, shuffle: bool) -> zbus::fdo::Result<()> {
        self.update_optimistic_state(|state| state.shuffle = shuffle);
        self.send(MprisCommand::SetShuffle(shuffle));
        Ok(())
    }

    #[zbus(property)]
    fn metadata(&self) -> HashMap<String, OwnedValue> {
        metadata_from_state(&self.state())
    }

    #[zbus(property)]
    fn volume(&self) -> f64 {
        clamp_volume(self.state().volume)
    }

    #[zbus(property)]
    fn set_volume(&self, volume: f64) -> zbus::fdo::Result<()> {
        let volume = clamp_volume(volume);
        self.update_optimistic_state(|state| state.volume = volume);
        self.send(MprisCommand::SetVolume(volume));
        Ok(())
    }

    #[zbus(property(emits_changed_signal = "false"))]
    fn position(&self) -> i64 {
        position_ms_to_us(self.state().position_ms)
    }

    #[zbus(property)]
    fn minimum_rate(&self) -> f64 {
        1.0
    }

    #[zbus(property)]
    fn maximum_rate(&self) -> f64 {
        1.0
    }

    #[zbus(property)]
    fn can_go_next(&self) -> bool {
        self.state().can_go_next
    }

    #[zbus(property)]
    fn can_go_previous(&self) -> bool {
        self.state().can_go_previous
    }

    #[zbus(property)]
    fn can_play(&self) -> bool {
        self.state().can_play
    }

    #[zbus(property)]
    fn can_pause(&self) -> bool {
        self.state().can_pause
    }

    #[zbus(property)]
    fn can_seek(&self) -> bool {
        self.state().can_seek
    }

    #[zbus(property)]
    fn can_control(&self) -> bool {
        self.state().can_control
    }
}

/// Build a valid, stable D-Bus object path for a track. Uses a SHA-256 prefix
/// so arbitrary Spotify ids/URIs can never produce an invalid path element.
pub fn track_object_path(track_id: &str, track_uri: &str) -> String {
    let key = if !track_id.trim().is_empty() {
        track_id.trim()
    } else {
        track_uri.trim()
    };
    if key.is_empty() {
        return MPRIS_NO_TRACK_PATH.to_string();
    }

    let digest = Sha256::digest(key.as_bytes());
    let mut hex = String::with_capacity(16);
    for byte in &digest[..8] {
        let _ = write!(hex, "{byte:02x}");
    }
    format!("/org/spruce/track/t{hex}")
}

fn track_path_for_state(state: &MprisState) -> String {
    let path = track_object_path(&state.track_id, &state.track_uri);
    if path == MPRIS_NO_TRACK_PATH && !state.title.trim().is_empty() {
        track_object_path(&state.title, "")
    } else {
        path
    }
}

fn has_track(state: &MprisState) -> bool {
    !state.track_id.trim().is_empty()
        || !state.track_uri.trim().is_empty()
        || !state.title.trim().is_empty()
}

fn playback_status(state: &MprisState) -> &'static str {
    if state.is_playing {
        "Playing"
    } else if !has_track(state) {
        "Stopped"
    } else {
        "Paused"
    }
}

/// Translate Spruce's internal repeat value to an MPRIS `LoopStatus`.
pub fn repeat_to_loop_status(repeat: &str) -> &'static str {
    match repeat.trim().to_ascii_lowercase().as_str() {
        "track" | "song" => "Track",
        "context" | "playlist" => "Playlist",
        _ => "None",
    }
}

/// Translate an MPRIS `LoopStatus` to Spruce's internal repeat value.
pub fn loop_status_to_repeat(loop_status: &str) -> Option<&'static str> {
    match loop_status.trim().to_ascii_lowercase().as_str() {
        "none" | "off" => Some("off"),
        "track" => Some("track"),
        "playlist" | "context" => Some("context"),
        _ => None,
    }
}

fn normalize_repeat(repeat: &str) -> &'static str {
    loop_status_to_repeat(repeat).unwrap_or("off")
}

fn clamp_volume(volume: f64) -> f64 {
    if volume.is_finite() {
        volume.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn normalize_state(mut state: MprisState) -> MprisState {
    state.repeat = normalize_repeat(&state.repeat).to_string();
    state.volume = clamp_volume(state.volume);
    state
}

fn position_ms_to_us(position_ms: u64) -> i64 {
    let micros = u128::from(position_ms).saturating_mul(1000);
    micros.min(i64::MAX as u128) as i64
}

fn position_us_to_ms(position_us: i64) -> u64 {
    (position_us.max(0) / 1000) as u64
}

fn duration_us(state: &MprisState) -> i64 {
    position_ms_to_us(state.duration_ms)
}

fn clamp_position_us(state: &MprisState, position_us: i64) -> i64 {
    let position_us = position_us.max(0);
    let duration = duration_us(state);
    if duration > 0 {
        position_us.min(duration)
    } else {
        position_us
    }
}

fn metadata_from_state(state: &MprisState) -> HashMap<String, OwnedValue> {
    let mut metadata = HashMap::new();
    if !has_track(state) {
        return metadata;
    }

    let path = track_path_for_state(state);
    if let Ok(path) = OwnedObjectPath::try_from(path) {
        if let Ok(value) = OwnedValue::try_from(Value::from(path)) {
            metadata.insert("mpris:trackid".to_string(), value);
        }
    }

    metadata.insert(
        "mpris:length".to_string(),
        OwnedValue::from(position_ms_to_us(state.duration_ms)),
    );
    metadata.insert(
        "xesam:title".to_string(),
        string_value(state.title.clone()),
    );
    metadata.insert(
        "xesam:artist".to_string(),
        string_array_value(state.artists.clone()),
    );
    metadata.insert(
        "xesam:album".to_string(),
        string_value(state.album.clone()),
    );
    metadata.insert(
        "mpris:artUrl".to_string(),
        string_value(state.art_url.clone()),
    );
    metadata.insert(
        "xesam:url".to_string(),
        string_value(state.track_uri.clone()),
    );

    metadata
}

fn string_array_value(values: Vec<String>) -> OwnedValue {
    OwnedValue::try_from(Value::from(values)).unwrap_or_else(|_| OwnedValue::from(0i64))
}

fn string_value(value: String) -> OwnedValue {
    OwnedValue::try_from(Value::from(value)).unwrap_or_else(|_| OwnedValue::from(0i64))
}

fn diff_properties(
    old: &MprisState,
    new: &MprisState,
) -> HashMap<&'static str, OwnedValue> {
    let mut changed = HashMap::new();

    let old_status = playback_status(old);
    let new_status = playback_status(new);
    if old_status != new_status {
        changed.insert(
            "PlaybackStatus",
            string_value(new_status.to_string()),
        );
    }

    if old.repeat != new.repeat {
        changed.insert(
            "LoopStatus",
            string_value(repeat_to_loop_status(&new.repeat).to_string()),
        );
    }

    if old.shuffle != new.shuffle {
        changed.insert("Shuffle", OwnedValue::from(new.shuffle));
    }

    if clamp_volume(old.volume) != clamp_volume(new.volume) {
        changed.insert("Volume", OwnedValue::from(clamp_volume(new.volume)));
    }

    if old.can_go_next != new.can_go_next {
        changed.insert("CanGoNext", OwnedValue::from(new.can_go_next));
    }
    if old.can_go_previous != new.can_go_previous {
        changed.insert("CanGoPrevious", OwnedValue::from(new.can_go_previous));
    }
    if old.can_play != new.can_play {
        changed.insert("CanPlay", OwnedValue::from(new.can_play));
    }
    if old.can_pause != new.can_pause {
        changed.insert("CanPause", OwnedValue::from(new.can_pause));
    }
    if old.can_seek != new.can_seek {
        changed.insert("CanSeek", OwnedValue::from(new.can_seek));
    }
    if old.can_control != new.can_control {
        changed.insert("CanControl", OwnedValue::from(new.can_control));
    }

    let old_metadata = metadata_from_state(old);
    let new_metadata = metadata_from_state(new);
    if old_metadata != new_metadata {
        changed.insert("Metadata", OwnedValue::from(new_metadata));
    }

    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_state() -> MprisState {
        MprisState {
            track_id: "4cOdK2wGLETKBW3PvgPWqT".to_string(),
            track_uri: "spotify:track:4cOdK2wGLETKBW3PvgPWqT".to_string(),
            title: "Never Gonna Give You Up".to_string(),
            artists: vec!["Rick Astley".to_string()],
            album: "Whenever You Need Somebody".to_string(),
            art_url: "https://i.scdn.co/image/example".to_string(),
            duration_ms: 213_000,
            position_ms: 1_000,
            is_playing: true,
            shuffle: false,
            repeat: "off".to_string(),
            volume: 0.75,
            ..Default::default()
        }
    }

    fn assert_valid_object_path(path: &str) {
        assert!(path.starts_with('/'));
        for element in path.split('/').skip(1) {
            assert!(!element.is_empty(), "empty element in {path}");
            assert!(
                element
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || ch == '_'),
                "bad character in {path}"
            );
            assert!(
                !element.chars().next().unwrap().is_ascii_digit(),
                "element starts with digit in {path}"
            );
        }
    }

    #[test]
    fn track_path_is_stable_and_valid() {
        assert_eq!(
            track_object_path("", ""),
            MPRIS_NO_TRACK_PATH.to_string()
        );
        assert_valid_object_path(MPRIS_NO_TRACK_PATH);

        let path = track_object_path("track id/with weird chars.ä", "");
        assert_valid_object_path(&path);
        assert!(path.starts_with("/org/spruce/track/"));
        assert_eq!(path, track_object_path("track id/with weird chars.ä", ""));

        let other = track_object_path("", "spotify:track:abc");
        assert_valid_object_path(&other);
        assert_ne!(path, other);
        assert_ne!(other, MPRIS_NO_TRACK_PATH);
    }

    #[test]
    fn metadata_contains_expected_fields() {
        let state = sample_state();
        let metadata = metadata_from_state(&state);

        assert_eq!(metadata.len(), 7);
        let title = String::try_from(metadata["xesam:title"].try_clone().unwrap()).unwrap();
        assert_eq!(title, state.title);
        let album = String::try_from(metadata["xesam:album"].try_clone().unwrap()).unwrap();
        assert_eq!(album, state.album);
        let art = String::try_from(metadata["mpris:artUrl"].try_clone().unwrap()).unwrap();
        assert_eq!(art, state.art_url);
        let url = String::try_from(metadata["xesam:url"].try_clone().unwrap()).unwrap();
        assert_eq!(url, state.track_uri);

        let length = i64::try_from(metadata["mpris:length"].try_clone().unwrap()).unwrap();
        assert_eq!(length, 213_000_000);

        let artists =
            Vec::<String>::try_from(metadata["xesam:artist"].try_clone().unwrap()).unwrap();
        assert_eq!(artists, state.artists);

        let track_path =
            OwnedObjectPath::try_from(metadata["mpris:trackid"].try_clone().unwrap()).unwrap();
        assert_valid_object_path(track_path.as_str());
        assert_eq!(
            track_path.as_str(),
            track_object_path(&state.track_id, &state.track_uri)
        );
    }

    #[test]
    fn empty_state_has_empty_metadata_and_stopped_status() {
        let state = MprisState::default();
        assert!(metadata_from_state(&state).is_empty());
        assert_eq!(playback_status(&state), "Stopped");

        let paused = MprisState {
            title: "Song".to_string(),
            is_playing: false,
            ..Default::default()
        };
        assert_eq!(playback_status(&paused), "Paused");
    }

    #[test]
    fn repeat_and_volume_mapping() {
        assert_eq!(repeat_to_loop_status("off"), "None");
        assert_eq!(repeat_to_loop_status("context"), "Playlist");
        assert_eq!(repeat_to_loop_status("track"), "Track");
        assert_eq!(loop_status_to_repeat("None"), Some("off"));
        assert_eq!(loop_status_to_repeat("Playlist"), Some("context"));
        assert_eq!(loop_status_to_repeat("Track"), Some("track"));
        assert_eq!(loop_status_to_repeat("bogus"), None);

        let normalized = normalize_state(MprisState {
            repeat: "Playlist".to_string(),
            volume: 5.0,
            ..Default::default()
        });
        assert_eq!(normalized.repeat, "context");
        assert_eq!(normalized.volume, 1.0);
        assert_eq!(clamp_volume(-1.0), 0.0);
        assert_eq!(clamp_volume(f64::NAN), 0.0);
    }

    #[test]
    fn diff_only_reports_changed_properties() {
        let old = MprisState::default();
        let new = sample_state();
        let changed = diff_properties(&old, &new);

        assert!(changed.contains_key("PlaybackStatus"));
        assert!(changed.contains_key("Metadata"));
        assert!(changed.contains_key("Volume"));
        assert!(!changed.contains_key("Shuffle"));
        assert!(!changed.contains_key("LoopStatus"));
        assert!(!changed.contains_key("CanGoNext"));

        let position_only = MprisState {
            position_ms: 5_000,
            ..new.clone()
        };
        assert!(diff_properties(&new, &position_only).is_empty());
    }

    #[test]
    fn service_update_emits_event_and_drains_commands() {
        let (events_tx, events_rx) = mpsc::channel::<MprisEvent>();
        let (commands_tx, commands_rx) = mpsc::channel::<MprisCommand>();
        let service = MprisService {
            inner: Arc::new(Inner {
                state: Mutex::new(MprisState::default()),
                commands_tx,
                commands_rx: Mutex::new(commands_rx),
                events_tx,
                ready: AtomicBool::new(false),
            }),
        };

        let mut state = sample_state();
        state.volume = 0.5;
        service.update(state.clone());
        assert_eq!(service.state().volume, 0.5);

        match events_rx.try_recv().expect("expected PropertiesChanged event") {
            MprisEvent::PropertiesChanged(changed) => {
                assert!(changed.contains_key("PlaybackStatus"));
                assert!(changed.contains_key("Metadata"));
                assert_eq!(
                    f64::try_from(changed["Volume"].try_clone().unwrap()).unwrap(),
                    0.5
                );
            }
            MprisEvent::Seeked(_) => panic!("unexpected Seeked event"),
        }

        // Position-only update should not emit a property signal.
        let mut moved = state;
        moved.position_ms += 500;
        service.update(moved);
        assert!(events_rx.try_recv().is_err());

        service.emit_seeked(1234);
        match events_rx.try_recv().expect("expected Seeked event") {
            MprisEvent::Seeked(us) => assert_eq!(us, 1_234_000),
            MprisEvent::PropertiesChanged(_) => panic!("unexpected PropertiesChanged event"),
        }

        service.inner.send_command(MprisCommand::Play);
        service.inner.send_command(MprisCommand::SetVolume(0.5));
        assert_eq!(
            service.drain_commands(),
            vec![MprisCommand::Play, MprisCommand::SetVolume(0.5)]
        );
        assert!(service.drain_commands().is_empty());
    }

    #[test]
    #[ignore = "requires a D-Bus session bus"]
    fn live_dbus_service_roundtrip() {
        let service = MprisService::start();
        for _ in 0..200 {
            if service.is_ready() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        assert!(service.is_ready(), "MPRIS service did not register");

        let conn = zbus::blocking::Connection::session().unwrap();
        let root = zbus::blocking::Proxy::new(
            &conn,
            MPRIS_BUS_NAME,
            MPRIS_PATH,
            MPRIS_ROOT_INTERFACE,
        )
        .unwrap();
        let player = zbus::blocking::Proxy::new(
            &conn,
            MPRIS_BUS_NAME,
            MPRIS_PATH,
            MPRIS_PLAYER_INTERFACE,
        )
        .unwrap();

        assert_eq!(root.get_property::<String>("Identity").unwrap(), "Spruce");
        assert_eq!(
            root.get_property::<String>("DesktopEntry").unwrap(),
            "spruce"
        );
        assert!(!root.get_property::<bool>("CanQuit").unwrap());
        assert!(root.get_property::<bool>("CanRaise").unwrap());
        assert!(!root.get_property::<bool>("HasTrackList").unwrap());
        assert_eq!(
            root.get_property::<Vec<String>>("SupportedUriSchemes")
                .unwrap(),
            vec!["spotify".to_string()]
        );
        assert_eq!(
            player.get_property::<String>("PlaybackStatus").unwrap(),
            "Stopped"
        );

        let state = sample_state();
        service.update(state.clone());

        let player = zbus::blocking::Proxy::new(
            &conn,
            MPRIS_BUS_NAME,
            MPRIS_PATH,
            MPRIS_PLAYER_INTERFACE,
        )
        .unwrap();
        assert_eq!(
            player.get_property::<String>("PlaybackStatus").unwrap(),
            "Playing"
        );
        assert_eq!(player.get_property::<String>("LoopStatus").unwrap(), "None");
        assert_eq!(player.get_property::<i64>("Position").unwrap(), 1_000_000);
        let metadata: HashMap<String, OwnedValue> =
            player.get_property("Metadata").unwrap();
        assert_eq!(
            String::try_from(metadata["xesam:title"].try_clone().unwrap()).unwrap(),
            state.title
        );
        let track_path = OwnedObjectPath::try_from(track_object_path(
            &state.track_id,
            &state.track_uri,
        ))
        .unwrap();
        let metadata_track =
            OwnedObjectPath::try_from(metadata["mpris:trackid"].try_clone().unwrap())
                .unwrap();
        assert_eq!(metadata_track.as_str(), track_path.as_str());

        player.call::<_, _, ()>("PlayPause", &()).unwrap();
        assert_eq!(service.drain_commands(), vec![MprisCommand::PlayPause]);

        player.set_property("Shuffle", true).unwrap();
        assert!(service.state().shuffle);
        assert_eq!(
            service.drain_commands(),
            vec![MprisCommand::SetShuffle(true)]
        );

        player.set_property("LoopStatus", "Playlist").unwrap();
        assert_eq!(service.state().repeat, "context");
        assert_eq!(
            service.drain_commands(),
            vec![MprisCommand::SetRepeat("context".to_string())]
        );

        player.set_property("Volume", 0.25).unwrap();
        assert_eq!(service.state().volume, 0.25);
        assert_eq!(
            service.drain_commands(),
            vec![MprisCommand::SetVolume(0.25)]
        );

        player.call::<_, _, ()>("Seek", &(-1_000_000i64)).unwrap();
        assert_eq!(service.state().position_ms, 0);
        assert_eq!(
            service.drain_commands(),
            vec![MprisCommand::SeekOffset(-1_000_000)]
        );

        player
            .call::<_, _, ()>("SetPosition", &(track_path, 42_000_000i64))
            .unwrap();
        assert_eq!(service.state().position_ms, 42_000);
        assert_eq!(
            service.drain_commands(),
            vec![MprisCommand::SetPosition(state.track_id.clone(), 42_000)]
        );

        root.call::<_, _, ()>("Raise", &()).unwrap();
        assert_eq!(service.drain_commands(), vec![MprisCommand::Raise]);
    }
}
