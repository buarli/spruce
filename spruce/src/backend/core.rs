use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use rand::{distributions::Alphanumeric, Rng};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use url::Url;

use super::css::{self, CssFile};
use super::error::{BackendError, BackendResult};
use super::local::{LocalPlayer, LocalStatus};
use super::models::*;
use super::write_atomic;

pub const REDIRECT_URI: &str = "http://127.0.0.1:8989/login";
/// Synthetic playback context used for the Liked Songs collection, which
/// Spotify's playback endpoint does not accept as a `context_uri`.
pub const LIKED_CONTEXT: &str = "spruce:liked";
const SCOPES: &str = "user-read-private user-read-email user-read-playback-state user-modify-playback-state user-read-currently-playing playlist-read-private user-library-read user-read-recently-played user-top-read user-follow-read streaming";
const MAX_API_ATTEMPTS: u32 = 4;
const RETRY_BASE_DELAY_MS: u64 = 200;

#[derive(Clone, Debug, Serialize)]
pub struct AuthStatus {
    pub logged_in: bool,
    pub client_id: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Token {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_at: u64,
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: u64,
}

pub struct Backend {
    pub config_dir: PathBuf,
    pub http: reqwest::blocking::Client,
    token: Mutex<Option<Token>>,
    refresh_lock: Mutex<()>,
    transport_lock: Mutex<()>,
    rate_limit_until: Mutex<Option<Instant>>,
    pub local: Arc<LocalPlayer>,
    cache_path: PathBuf,
    detail_dir: PathBuf,
    details: Mutex<HashMap<String, DetailData>>,
}

impl Backend {
    pub fn new() -> Arc<Self> {
        let config_dir = config_root();
        let _ = fs::create_dir_all(&config_dir);
        css::seed_defaults(&config_dir);
        let detail_dir = config_dir.join("cache").join("details");
        let _ = fs::create_dir_all(&detail_dir);
        let token = load_token(&config_dir);
        let has_token = token.is_some();
        let http = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(30))
            .user_agent("Spruce/0.2 (native GPUI)")
            .build()
            .expect("failed to build HTTP client");
        let local = Arc::new(LocalPlayer::new(config_dir.clone()));
        if has_token {
            local.start();
        }
        Arc::new(Self {
            cache_path: config_dir.join("cache.json"),
            config_dir,
            http,
            token: Mutex::new(token),
            refresh_lock: Mutex::new(()),
            transport_lock: Mutex::new(()),
            rate_limit_until: Mutex::new(None),
            local,
            detail_dir,
            details: Mutex::new(HashMap::new()),
        })
    }

    pub fn auth_status(&self) -> AuthStatus {
        AuthStatus {
            logged_in: self.token.lock().ok().is_some_and(|token| token.is_some()),
            client_id: effective_client_id(&self.config_dir),
        }
    }

    pub fn local_status(&self) -> LocalStatus {
        self.local.status()
    }

    pub fn set_client_id(&self, id: &str) -> BackendResult<()> {
        let trimmed = id.trim();
        let client_id = if trimmed.is_empty() {
            Value::Null
        } else {
            Value::String(trimmed.to_string())
        };
        let encoded = serde_json::to_string_pretty(&json!({ "client_id": client_id }))
            .map_err(|error| BackendError::storage(error.to_string()))?;
        write_atomic(&config_path(&self.config_dir), &encoded, true)
    }

    pub fn set_soloist_key(&self, key: &str) -> BackendResult<()> {
        let trimmed = key.trim();
        if trimmed.is_empty() {
            return Err(BackendError::invalid_input("Paste your Spotify Soloist key first."));
        }
        write_atomic(&self.config_dir.join("soloist-key"), trimmed, true)?;
        self.local.restart();
        Ok(())
    }

    pub fn load_cache(&self) -> CacheData {
        fs::read_to_string(&self.cache_path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn save_cache(&self, cache: &CacheData) {
        if let Ok(encoded) = serde_json::to_string(cache) {
            let _ = write_atomic(&self.cache_path, &encoded, true);
        }
    }

    pub fn login(&self) -> BackendResult<()> {
        let Some(client_id) = effective_client_id(&self.config_dir) else {
            return Err(BackendError::config("Enter your Spotify Client ID first."));
        };
        let verifier = random_string(96);
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        let csrf = random_string(32);
        let listener = TcpListener::bind("127.0.0.1:8989").map_err(|error| {
            BackendError::auth(format!(
                "Could not open sign-in port 8989: {error}. Close any other sign-in in progress and try again."
            ))
        })?;
        let mut auth_url = Url::parse("https://accounts.spotify.com/authorize").unwrap();
        auth_url
            .query_pairs_mut()
            .append_pair("client_id", &client_id)
            .append_pair("response_type", "code")
            .append_pair("redirect_uri", REDIRECT_URI)
            .append_pair("scope", SCOPES)
            .append_pair("code_challenge_method", "S256")
            .append_pair("code_challenge", &challenge)
            .append_pair("state", &csrf);
        if let Err(error) = open::that(auth_url.as_str()) {
            return Err(BackendError::auth(format!(
                "Could not open your browser: {error}. Open this URL manually: {}",
                auth_url.as_str()
            )));
        }
        let code = wait_for_code(listener, &csrf)?;
        let response = self
            .http
            .post("https://accounts.spotify.com/api/token")
            .form(&[
                ("grant_type", "authorization_code"),
                ("code", code.as_str()),
                ("redirect_uri", REDIRECT_URI),
                ("client_id", client_id.as_str()),
                ("code_verifier", verifier.as_str()),
            ])
            .send()
            .map_err(|error| BackendError::network(format!("Could not reach Spotify: {error}")))?;
        let status = response.status();
        let text = response.text().unwrap_or_default();
        if !status.is_success() {
            return Err(BackendError::auth(format!(
                "Spotify rejected the sign-in ({}): {}",
                status.as_u16(),
                spotify_error_message(&text)
            )));
        }
        let token = parse_token_response(&text, None)?;
        persist_token(&self.config_dir, &token)?;
        if let Ok(mut guard) = self.token.lock() {
            *guard = Some(token);
        }
        self.local.start();
        Ok(())
    }

    pub fn logout(&self) -> BackendResult<()> {
        if let Ok(mut guard) = self.token.lock() {
            *guard = None;
        }
        self.local.sign_out();
        let _ = fs::remove_file(token_path(&self.config_dir));
        let mut cache = self.load_cache();
        cache.profile = None;
        cache.playlists.clear();
        cache.recently_played.clear();
        cache.dismissed_recent.clear();
        cache.recommended_playlists.clear();
        cache.favourite_artists.clear();
        cache.playback = None;
        self.save_cache(&cache);
        if let Ok(mut details) = self.details.lock() {
            details.clear();
        }
        let _ = fs::remove_dir_all(&self.detail_dir);
        let _ = fs::create_dir_all(&self.detail_dir);
        Ok(())
    }

    fn refresh_token(&self, current: &Token) -> BackendResult<Token> {
        let Some(refresh) = current.refresh_token.as_deref().filter(|value| !value.is_empty()) else {
            return Err(BackendError::auth("Your session expired. Sign in again."));
        };
        let Some(client_id) = effective_client_id(&self.config_dir) else {
            return Err(BackendError::config("Set a Spotify Client ID first."));
        };
        let response = self
            .http
            .post("https://accounts.spotify.com/api/token")
            .form(&[
                ("grant_type", "refresh_token"),
                ("refresh_token", refresh),
                ("client_id", client_id.as_str()),
            ])
            .send()
            .map_err(|error| BackendError::network(format!("Could not refresh sign-in: {error}")))?;
        let status = response.status();
        let text = response.text().unwrap_or_default();
        if !status.is_success() {
            return Err(BackendError::auth(format!(
                "Session refresh failed ({}): {}",
                status.as_u16(),
                spotify_error_message(&text)
            )));
        }
        let token = parse_token_response(&text, Some(current))?;
        persist_token(&self.config_dir, &token)?;
        Ok(token)
    }

    fn access_token(&self, force: bool) -> BackendResult<String> {
        let current = {
            let guard = self
                .token
                .lock()
                .map_err(|_| BackendError::auth("Session lock failed."))?;
            guard
                .clone()
                .ok_or_else(|| BackendError::auth("Not signed in."))?
        };
        if !force && current.expires_at > now_secs() + 45 {
            return Ok(current.access_token);
        }
        // Home data and cover requests can run concurrently, so serialize token
        // refreshes and reuse a token another thread has already renewed.
        let _refresh_guard = self
            .refresh_lock
            .lock()
            .map_err(|_| BackendError::auth("Session lock failed."))?;
        let latest = {
            let guard = self
                .token
                .lock()
                .map_err(|_| BackendError::auth("Session lock failed."))?;
            guard
                .clone()
                .ok_or_else(|| BackendError::auth("Not signed in."))?
        };
        if latest.access_token != current.access_token
            || (!force && latest.expires_at > now_secs() + 45)
        {
            return Ok(latest.access_token);
        }
        let refreshed = self.refresh_token(&latest)?;
        let access = refreshed.access_token.clone();
        let mut guard = self
            .token
            .lock()
            .map_err(|_| BackendError::auth("Session lock failed."))?;
        *guard = Some(refreshed);
        Ok(access)
    }

    pub fn api(&self, method: &str, path: &str, body: Option<&Value>) -> BackendResult<Value> {
        let path = path.trim();
        if !path.starts_with('/') {
            return Err(BackendError::invalid_input("API path must start with /."));
        }
        if let Some(remaining) = self.rate_limit_remaining() {
            return Err(BackendError::rate_limited(remaining.as_secs().max(1)));
        }
        let method = reqwest::Method::from_bytes(method.trim().to_uppercase().as_bytes())
            .map_err(|_| BackendError::invalid_input("Invalid HTTP method."))?;
        let url = format!("https://api.spotify.com/v1{path}");
        let mut token = self.access_token(false)?;
        let mut transient_retries = 0u32;
        let mut refreshed = false;
        loop {
            let response = match self.send_request(&method, &url, body, &token) {
                Ok(response) => response,
                Err(error) => {
                    if is_transient_error(&error) && transient_retries + 1 < MAX_API_ATTEMPTS {
                        let delay = retry_delay(transient_retries);
                        transient_retries += 1;
                        std::thread::sleep(delay);
                        continue;
                    }
                    return Err(BackendError::network(format!("Network error: {error}")));
                }
            };
            let status = response.status();
            if status == reqwest::StatusCode::UNAUTHORIZED && !refreshed {
                refreshed = true;
                token = self.access_token(true)?;
                continue;
            }
            if is_transient_status(status) && transient_retries + 1 < MAX_API_ATTEMPTS {
                let delay = retry_delay(transient_retries);
                transient_retries += 1;
                drop(response);
                std::thread::sleep(delay);
                continue;
            }
            return self.handle_api_response(response);
        }
    }

    fn handle_api_response(&self, response: reqwest::blocking::Response) -> BackendResult<Value> {
        if response.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
            return Err(self.note_rate_limit(response));
        }
        interpret_response(response)
    }

    fn rate_limit_remaining(&self) -> Option<Duration> {
        let guard = self.rate_limit_until.lock().ok()?;
        let until = (*guard)?;
        let now = Instant::now();
        (until > now).then(|| until - now)
    }

    fn note_rate_limit(&self, response: reqwest::blocking::Response) -> BackendError {
        let secs = response
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.trim().parse::<f64>().ok())
            .map(|secs| secs.ceil() as u64)
            .unwrap_or(10)
            .clamp(1, 120);
        if let Ok(mut guard) = self.rate_limit_until.lock() {
            *guard = Some(Instant::now() + Duration::from_secs(secs));
        }
        BackendError::rate_limited(secs)
    }

    fn send_request(
        &self,
        method: &reqwest::Method,
        url: &str,
        body: Option<&Value>,
        access: &str,
    ) -> Result<reqwest::blocking::Response, reqwest::Error> {
        let mut request = self.http.request(method.clone(), url).bearer_auth(access);
        match body {
            Some(body) => {
                request = request.json(body);
            }
            None if method != reqwest::Method::GET && method != reqwest::Method::HEAD => {
                // Spotify rejects bodyless POST/PUT requests without Content-Length (411).
                request = request.header(reqwest::header::CONTENT_LENGTH, "0");
            }
            None => {}
        }
        request.send()
    }

    pub fn profile(&self) -> BackendResult<Profile> {
        self.api("GET", "/me", None).map(|value| parse_profile(&value))
    }

    pub fn playlists(&self) -> BackendResult<Vec<Playlist>> {
        let value = self.api(
            "GET",
            "/me/playlists?limit=50&fields=items(id,name,uri,owner(display_name),images,items(total))",
            None,
        )?;
        Ok(value
            .get("items")
            .and_then(Value::as_array)
            .map(|items| items.iter().filter_map(parse_playlist).collect())
            .unwrap_or_default())
    }

    pub fn recently_played(&self) -> BackendResult<Vec<Track>> {
        // Fetch extra entries, deduplicate repeats, then keep the 12 most
        // recent unique tracks.
        let value = self.api("GET", "/me/player/recently-played?limit=50", None)?;
        let tracks = value
            .get("items")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|entry| entry.get("track").and_then(parse_track))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        Ok(dedupe_tracks(tracks, Some(12)))
    }

    pub fn playback(&self) -> BackendResult<Option<Playback>> {
        Ok(parse_playback(&self.api("GET", "/me/player", None)?))
    }

    pub fn devices(&self) -> BackendResult<Vec<Device>> {
        let value = self.api("GET", "/me/player/devices", None)?;
        Ok(value
            .get("devices")
            .and_then(Value::as_array)
            .map(|devices| devices.iter().filter_map(parse_device).collect())
            .unwrap_or_default())
    }

    pub fn queue(&self) -> BackendResult<QueueData> {
        let value = self.api("GET", "/me/player/queue", None)?;
        Ok(parse_queue(&value))
    }

    pub fn add_to_queue(&self, uri: &str) -> BackendResult<()> {
        let uri = uri.trim();
        if uri.is_empty() {
            return Err(BackendError::invalid_input("This track cannot be queued."));
        }
        self.api(
            "POST",
            &format!("/me/player/queue?uri={}", encode_component(uri)),
            None,
        )
        .map(|_| ())
    }

    pub fn fetch_home(&self) -> BackendResult<HomeData> {
        std::thread::scope(|scope| {
            let profile = scope.spawn(|| self.profile());
            let playlists = scope.spawn(|| self.playlists().unwrap_or_default());
            let recently_played = scope.spawn(|| self.recently_played().unwrap_or_default());
            let playback = scope.spawn(|| self.playback().ok().flatten());
            let favourites = scope.spawn(|| self.favourite_artists().unwrap_or_default());
            let profile = profile
                .join()
                .map_err(|_| BackendError::other("Could not load your Spotify profile."))??;
            let playlists = playlists.join().unwrap_or_default();
            let recently_played = recently_played.join().unwrap_or_default();
            let playback = playback.join().unwrap_or(None);
            let favourite_artists = favourites.join().unwrap_or_default();
            let recommended_playlists =
                self.recommended_playlists(&favourite_artists, &recently_played, &playlists);
            Ok(HomeData {
                profile: Some(profile),
                playlists,
                recently_played,
                playback,
                recommended_playlists,
                favourite_artists,
            })
        })
    }

    /// Finds artists the listener follows or listens to most. New logins
    /// grant `user-follow-read`/`user-top-read`; older sessions without those
    /// scopes fall back to artists ranked from liked songs and saved albums.
    pub fn favourite_artists(&self) -> BackendResult<Vec<Artist>> {
        if let Ok(value) = self.api("GET", "/me/following?type=artist&limit=50", None) {
            let artists = value
                .pointer("/artists/items")
                .and_then(Value::as_array)
                .map(|items| items.iter().map(parse_artist).collect::<Vec<_>>())
                .unwrap_or_default();
            let artists = dedupe_artists(artists, Some(8));
            if !artists.is_empty() {
                return Ok(artists);
            }
        }
        if let Ok(value) = self.api(
            "GET",
            "/me/top/artists?limit=8&time_range=medium_term",
            None,
        ) {
            let artists = value
                .get("items")
                .and_then(Value::as_array)
                .map(|items| items.iter().map(parse_artist).collect::<Vec<_>>())
                .unwrap_or_default();
            let artists = dedupe_artists(artists, Some(8));
            if !artists.is_empty() {
                return Ok(artists);
            }
        }

        let (liked, albums) = std::thread::scope(|scope| {
            let liked = scope.spawn(|| self.api("GET", "/me/tracks?limit=50", None));
            let albums = scope.spawn(|| self.api("GET", "/me/albums?limit=50", None));
            (
                liked.join().ok().and_then(Result::ok),
                albums.join().ok().and_then(Result::ok),
            )
        });
        let liked_tracks: Vec<Track> = liked
            .as_ref()
            .and_then(|value| value.get("items"))
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|entry| entry.get("track").and_then(parse_track))
                    .collect()
            })
            .unwrap_or_default();
        let saved_albums: Vec<Album> = albums
            .as_ref()
            .and_then(|value| value.get("items"))
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|entry| entry.get("album"))
                    .map(parse_album)
                    .filter(|album| !album.name.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        let mut ranked = rank_artists_from_library(&liked_tracks, &saved_albums, 8);
        if ranked.is_empty() {
            let recent = self.recently_played().unwrap_or_default();
            ranked = rank_artists_from_library(&recent, &[], 8);
        }
        if ranked.is_empty() {
            return Ok(Vec::new());
        }
        let enriched: Vec<Artist> = std::thread::scope(|scope| {
            let handles: Vec<_> = ranked
                .into_iter()
                .map(|artist| {
                    let original = artist.clone();
                    scope.spawn(move || {
                        if original.id.is_empty() {
                            return original;
                        }
                        match self.api(
                            "GET",
                            &format!("/artists/{}", encode_component(&original.id)),
                            None,
                        ) {
                            Ok(value) => {
                                let mut detail = parse_artist(&value);
                                if detail.name.trim().is_empty() {
                                    detail.name = original.name;
                                }
                                if detail.id.is_empty() {
                                    detail.id = original.id;
                                }
                                detail
                            }
                            Err(_) => original,
                        }
                    })
                })
                .collect();
            handles
                .into_iter()
                .filter_map(|handle| handle.join().ok())
                .collect()
        });
        Ok(dedupe_artists(enriched, Some(8)))
    }

    /// Builds a playlist shelf from searches for the listener's top artists.
    /// Spotify's editorial/recommendation endpoints are unavailable to many
    /// apps, so this uses the open catalog search with taste-based seeds.
    pub fn recommended_playlists(
        &self,
        favourites: &[Artist],
        recent: &[Track],
        own_playlists: &[Playlist],
    ) -> Vec<Playlist> {
        let own_ids: HashSet<String> = own_playlists
            .iter()
            .filter(|playlist| !playlist.id.is_empty())
            .map(|playlist| playlist.id.clone())
            .collect();
        fn push_seed(seeds: &mut Vec<String>, name: &str) {
            let trimmed = name.trim();
            if trimmed.is_empty() || seeds.iter().any(|seed| seed.eq_ignore_ascii_case(trimmed)) {
                return;
            }
            seeds.push(trimmed.to_string());
        }
        let mut seeds: Vec<String> = Vec::new();
        for artist in favourites.iter().take(4) {
            push_seed(&mut seeds, &artist.name);
        }
        if seeds.is_empty() {
            'recent_seeds: for track in recent {
                for artist in &track.artists {
                    push_seed(&mut seeds, &artist.name);
                    if seeds.len() >= 4 {
                        break 'recent_seeds;
                    }
                }
            }
        }
        if seeds.is_empty() {
            return Vec::new();
        }

        let searched: Vec<(String, Value)> = std::thread::scope(|scope| {
            let handles: Vec<_> = seeds
                .iter()
                .map(|seed| {
                    let seed = seed.clone();
                    let path = format!(
                        "/search?q={}&type=playlist&limit=6",
                        encode_component(&seed)
                    );
                    let backend = self;
                    let handle = scope.spawn(move || backend.api("GET", &path, None));
                    (seed, handle)
                })
                .collect();
            handles
                .into_iter()
                .map(|(seed, handle)| {
                    let value = handle.join().ok().and_then(Result::ok).unwrap_or(Value::Null);
                    (seed, value)
                })
                .collect()
        });

        let mut seen: HashSet<String> = HashSet::new();
        let mut recommended: Vec<Playlist> = Vec::new();
        for (seed, value) in searched {
            let items = value
                .pointer("/playlists/items")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let candidates: Vec<(Playlist, String)> = items
                .iter()
                .filter_map(|entry| {
                    let playlist = parse_playlist(entry)?;
                    if playlist.id.is_empty() || own_ids.contains(&playlist.id) {
                        return None;
                    }
                    Some((playlist, text(entry, "description")))
                })
                .collect();
            let matched: Vec<(Playlist, String)> = candidates
                .iter()
                .filter(|(playlist, description)| {
                    playlist_matches_artist(&playlist.name, description, &seed)
                })
                .cloned()
                .collect();
            // Prefer titles/descriptions that actually mention the artist.
            // If search finds no direct match, keep its top result as a
            // genre-level suggestion instead of showing nothing.
            let picked_candidates = if matched.is_empty() {
                candidates.into_iter().take(1).collect::<Vec<_>>()
            } else {
                matched
            };
            let mut picked = 0usize;
            for (playlist, _) in picked_candidates {
                if !seen.insert(playlist.id.clone()) {
                    continue;
                }
                recommended.push(playlist);
                picked += 1;
                if picked >= 3 || recommended.len() >= 8 {
                    break;
                }
            }
            if recommended.len() >= 8 {
                break;
            }
        }
        recommended.truncate(8);
        recommended
    }

    pub fn search(&self, query: &str) -> BackendResult<SearchResults> {
        let encoded = encode_component(query.trim());
        let value = self.api(
            "GET",
            &format!("/search?q={encoded}&type=track,playlist,album,artist&limit=6"),
            None,
        )?;
        Ok(parse_search(&value))
    }

    pub fn invalidate_detail(&self, kind: &str, id: Option<&str>) {
        let key = format!("{kind}:{}", id.unwrap_or(""));
        if let Ok(mut details) = self.details.lock() {
            details.remove(&key);
        }
        let disk_path = self
            .detail_dir
            .join(format!("{}.json", key.replace(['/', '\\', ':'], "_")));
        let _ = fs::remove_file(disk_path);
    }

    pub fn detail(&self, kind: &str, id: Option<&str>) -> BackendResult<DetailData> {
        let key = format!("{kind}:{}", id.unwrap_or(""));
        if let Ok(details) = self.details.lock() {
            if let Some(detail) = details.get(&key) {
                return Ok(detail.clone());
            }
        }
        let disk_path = self.detail_dir.join(format!("{}.json", key.replace(['/', '\\', ':'], "_")));
        if let Ok(text) = fs::read_to_string(&disk_path) {
            if let Ok(detail) = serde_json::from_str::<DetailData>(&text) {
                if let Ok(mut details) = self.details.lock() {
                    details.insert(key.clone(), detail.clone());
                }
                return Ok(detail);
            }
        }
        let detail = self.fetch_detail(kind, id)?;
        if let Ok(encoded) = serde_json::to_string(&detail) {
            let _ = write_atomic(&disk_path, &encoded, true);
        }
        if let Ok(mut details) = self.details.lock() {
            details.insert(key, detail.clone());
        }
        Ok(detail)
    }

    fn fetch_detail(&self, kind: &str, id: Option<&str>) -> BackendResult<DetailData> {
        match kind {
            "liked" => {
                let value = self.api("GET", "/me/tracks?limit=50", None)?;
                let tracks: Vec<Track> = value
                    .get("items")
                    .and_then(Value::as_array)
                    .map(|items| items.iter().filter_map(|entry| entry.get("track").and_then(parse_track)).collect())
                    .unwrap_or_default();
                let count = tracks.len();
                Ok(DetailData {
                    kind: "liked".to_string(),
                    id: String::new(),
                    title: "Liked Songs".to_string(),
                    subtitle: format!("{count} songs in your collection"),
                    image: None,
                    context_uri: Some(LIKED_CONTEXT.to_string()),
                    tracks,
                })
            }
            "playlist" => {
                let Some(id) = id else { return Err(BackendError::invalid_input("Missing playlist id.")) };
                let value = self.api("GET", &format!("/playlists/{}", encode_component(id)), None)?;
                let playlist = parse_playlist(&value).ok_or_else(|| BackendError::not_found("Playlist not found."))?;
                let tracks: Vec<Track> = value
                    .pointer("/tracks/items")
                    .or_else(|| value.pointer("/items/items"))
                    .and_then(Value::as_array)
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(|entry| {
                                entry
                                    .get("track")
                                    .or_else(|| entry.get("item"))
                                    .and_then(parse_track)
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let total_tracks = playlist.total_tracks.max(tracks.len() as u64);
                Ok(DetailData {
                    kind: "playlist".to_string(),
                    id: id.to_string(),
                    title: playlist.name,
                    subtitle: format!("{} · {} songs", playlist.owner, total_tracks),
                    image: pick_image(&playlist.images, 1),
                    context_uri: Some(if playlist.uri.is_empty() {
                        format!("spotify:playlist:{id}")
                    } else {
                        playlist.uri
                    }),
                    tracks,
                })
            }
            "album" => {
                let Some(id) = id else { return Err(BackendError::invalid_input("Missing album id.")) };
                let value = self.api("GET", &format!("/albums/{}", encode_component(id)), None)?;
                let album = parse_album(&value);
                let mut tracks: Vec<Track> = value
                    .pointer("/tracks/items")
                    .and_then(Value::as_array)
                    .map(|items| items.iter().filter_map(parse_track).collect())
                    .unwrap_or_default();
                for track in &mut tracks {
                    if track.album.is_none() {
                        track.album = Some(album.clone());
                    }
                }
                let artists = album
                    .artists
                    .iter()
                    .map(|artist| artist.name.clone())
                    .collect::<Vec<_>>()
                    .join(", ");
                let year = album.release_date.get(..4).unwrap_or(&album.release_date).to_string();
                let total_tracks = tracks.len() as u64;
                Ok(DetailData {
                    kind: "album".to_string(),
                    id: id.to_string(),
                    title: album.name.clone(),
                    subtitle: format!("{artists} · {year} · {total_tracks} songs"),
                    image: pick_image(&album.images, 1),
                    context_uri: Some(if album.uri.is_empty() {
                        format!("spotify:album:{id}")
                    } else {
                        album.uri
                    }),
                    tracks,
                })
            }
            "artist" => {
                let Some(id) = id else { return Err(BackendError::invalid_input("Missing artist id.")) };
                let value = self.api("GET", &format!("/artists/{}", encode_component(id)), None)?;
                let artist = parse_artist(&value);
                let top = self
                    .api("GET", &format!("/artists/{}/top-tracks?market=from_token", encode_component(id)), None)
                    .unwrap_or(Value::Null);
                let mut tracks: Vec<Track> = top
                    .get("tracks")
                    .and_then(Value::as_array)
                    .map(|items| items.iter().filter_map(parse_track).collect())
                    .unwrap_or_default();
                if tracks.is_empty() && !artist.name.trim().is_empty() {
                    let query = encode_component(artist.name.trim());
                    let search = self
                        .api(
                            "GET",
                            &format!("/search?q={query}&type=track&limit=20"),
                            None,
                        )
                        .unwrap_or(Value::Null);
                    let searched: Vec<Track> = search
                        .pointer("/tracks/items")
                        .and_then(Value::as_array)
                        .map(|items| {
                            items
                                .iter()
                                .filter_map(parse_track)
                                .filter(|track| {
                                    track.artists.iter().any(|candidate| {
                                        (!artist.id.is_empty() && candidate.id == artist.id)
                                            || candidate
                                                .name
                                                .trim()
                                                .eq_ignore_ascii_case(artist.name.trim())
                                    })
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    tracks = dedupe_tracks(searched, Some(10));
                }
                let mut subtitle = artist.genres.iter().take(4).cloned().collect::<Vec<_>>().join(" · ");
                if artist.followers > 0 {
                    if !subtitle.is_empty() {
                        subtitle.push_str(" · ");
                    }
                    subtitle.push_str(&format!("{} followers", artist.followers));
                }
                Ok(DetailData {
                    kind: "artist".to_string(),
                    id: id.to_string(),
                    title: artist.name.clone(),
                    subtitle,
                    image: pick_image(&artist.images, 1),
                    context_uri: Some(format!("spotify:artist:{id}")),
                    tracks,
                })
            }
            _ => Err(BackendError::not_found("Unknown detail view.")),
        }
    }

    fn lock_transport(&self) -> std::sync::MutexGuard<'_, ()> {
        self.transport_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn play(
        &self,
        preferred_device: Option<&str>,
        active_device: Option<&str>,
        body: Value,
    ) -> BackendResult<()> {
        let _transport = self.lock_transport();
        self.play_unlocked(preferred_device, active_device, body)
    }

    fn play_unlocked(
        &self,
        preferred_device: Option<&str>,
        active_device: Option<&str>,
        body: Value,
    ) -> BackendResult<()> {
        let local = self.local.status();
        let selected = preferred_device
            .filter(|id| !id.is_empty())
            .map(ToOwned::to_owned)
            .or_else(|| local.running.then(|| local.device_id.clone()))
            .or_else(|| active_device.filter(|id| !id.is_empty()).map(ToOwned::to_owned));
        let play_path = |device_id: Option<&str>| match device_id {
            Some(id) if !id.is_empty() => {
                format!("/me/player/play?device_id={}", encode_component(id))
            }
            _ => "/me/player/play".to_string(),
        };
        let first_error = match self.api("PUT", &play_path(selected.as_deref()), Some(&body)) {
            Ok(_) => return Ok(()),
            Err(error) => error,
        };
        if first_error.is_restriction_violated() {
            if let Ok(Some(playback)) = self.playback() {
                if playback.is_playing {
                    let current_uri = playback
                        .item
                        .as_ref()
                        .map(|track| track.uri.as_str())
                        .unwrap_or_default();
                    let is_resume =
                        body.get("uris").is_none() && body.get("context_uri").is_none();
                    let offset_matches = body
                        .pointer("/offset/uri")
                        .and_then(Value::as_str)
                        .is_some_and(|uri| uri == current_uri);
                    let first_uri_matches = body
                        .get("uris")
                        .and_then(Value::as_array)
                        .and_then(|uris| uris.first())
                        .and_then(Value::as_str)
                        .is_some_and(|uri| uri == current_uri);
                    if is_resume || offset_matches || first_uri_matches {
                        return Ok(());
                    }
                }
            }
        }
        if !first_error.is_retryable_play() {
            return Err(first_error);
        }

        // The target device is listed but idle/inactive. Wake it up by
        // transferring playback to it, then retry the play command. Spotify
        // can take a moment to expose the freshly activated Connect device, so
        // retry briefly before falling back to other listed devices.
        let devices = self.devices().unwrap_or_default();
        let mut candidates: Vec<String> = Vec::new();
        let mut add_candidate = |id: &str| {
            if !id.is_empty() && !candidates.iter().any(|existing| existing == id) {
                candidates.push(id.to_string());
            }
        };
        if let Some(id) = selected.as_deref() {
            if devices.iter().any(|device| device.id == id)
                || (local.running && id == local.device_id)
            {
                add_candidate(id);
            }
        }
        if local.running {
            add_candidate(&local.device_id);
        }
        for device in devices.iter().filter(|device| device.is_active) {
            add_candidate(&device.id);
        }
        for device in &devices {
            add_candidate(&device.id);
        }

        let mut last_error = first_error;
        for candidate in candidates {
            let _ = self.transfer(&candidate);
            let attempts = if local.running && candidate == local.device_id {
                20
            } else {
                8
            };
            for attempt in 0..attempts {
                if attempt > 0 {
                    std::thread::sleep(Duration::from_millis(250));
                }
                match self.api("PUT", &play_path(Some(&candidate)), Some(&body)) {
                    Ok(_) => return Ok(()),
                    Err(error) if error.is_retryable_play() => {
                        let restricted = error.is_restriction_violated();
                        last_error = error;
                        // A restriction that survives a device wake-up is
                        // usually about the item itself; don't hammer Spotify.
                        if restricted && attempt >= 7 {
                            break;
                        }
                    }
                    Err(error) if error.is_rate_limited() => return Err(error),
                    Err(error) => {
                        last_error = error;
                        break;
                    }
                }
            }
        }
        Err(last_error)
    }

    pub fn pause(&self, device_id: Option<&str>) -> BackendResult<()> {
        let _transport = self.lock_transport();
        let path = match device_id.filter(|id| !id.is_empty()) {
            Some(id) => format!("/me/player/pause?device_id={}", encode_component(id)),
            None => "/me/player/pause".to_string(),
        };
        match self.api("PUT", &path, None) {
            Ok(_) => Ok(()),
            Err(error) if error.is_restriction_violated() => {
                match self.playback() {
                    Ok(Some(playback)) if !playback.is_playing => Ok(()),
                    _ => Err(error),
                }
            }
            Err(error) => Err(error),
        }
    }

    pub fn next(&self, context_hint: Option<&str>) -> BackendResult<()> {
        let _transport = self.lock_transport();
        match self.api("POST", "/me/player/next", None) {
            Ok(_) => Ok(()),
            Err(error) if error.is_restriction_violated() => {
                let queue_empty = match self.queue() {
                    Ok(queue) => queue.queue.is_empty(),
                    Err(_) => false,
                };
                if queue_empty {
                    // Spotify refuses to skip when its queue has no upcoming
                    // item. Fall back to advancing inside the playlist, album
                    // or collection that is currently playing.
                    if self.play_next_in_context(context_hint, None, false)? {
                        return Ok(());
                    }
                    return Ok(());
                }
                Err(error)
            }
            Err(error) => Err(error),
        }
    }

    pub fn next_in_context(
        &self,
        context_hint: Option<&str>,
        current_uri_hint: Option<&str>,
        repeat_context_hint: bool,
    ) -> BackendResult<bool> {
        let _transport = self.lock_transport();
        self.play_next_in_context(context_hint, current_uri_hint, repeat_context_hint)
    }

    fn play_next_in_context(
        &self,
        context_hint: Option<&str>,
        current_uri_hint: Option<&str>,
        repeat_context_hint: bool,
    ) -> BackendResult<bool> {
        if let Ok(queue) = self.queue() {
            if !queue.queue.is_empty() {
                // Spotify does have an upcoming queue (for example a track the
                // user explicitly queued); let the normal skip handle it.
                return Ok(false);
            }
        }
        let playback = self.playback().ok().flatten();
        let Some(current_uri) = playback
            .as_ref()
            .and_then(|playback| playback.item.as_ref())
            .map(|track| track.uri.clone())
            .filter(|uri| !uri.is_empty())
            .or_else(|| {
                current_uri_hint
                    .filter(|uri| !uri.is_empty())
                    .map(ToOwned::to_owned)
            })
        else {
            return Ok(false);
        };
        let context_uri = playback
            .as_ref()
            .and_then(|playback| playback.context_uri.clone())
            .filter(|uri| !uri.is_empty())
            .or_else(|| {
                context_hint
                    .filter(|uri| !uri.is_empty())
                    .map(ToOwned::to_owned)
            });
        let Some(context_uri) = context_uri else {
            return Ok(false);
        };
        let Ok(uris) = self.context_track_uris(&context_uri) else {
            return Ok(false);
        };
        let repeat_context = playback
            .as_ref()
            .map(|playback| playback.repeat_state == "context")
            .unwrap_or(repeat_context_hint);
        let Some(next_uri) = next_uri_in_list(&uris, &current_uri, repeat_context) else {
            return Ok(false);
        };
        let device_id = playback
            .as_ref()
            .and_then(|playback| playback.device.as_ref())
            .map(|device| device.id.clone());
        let body = if is_collection_context(&context_uri) || !context_uri.starts_with("spotify:") {
            json!({ "uris": [next_uri] })
        } else if context_uri.starts_with("spotify:artist:") {
            json!({ "uris": [next_uri] })
        } else {
            json!({
                "context_uri": context_uri,
                "offset": { "uri": next_uri }
            })
        };
        self.play_unlocked(device_id.as_deref(), device_id.as_deref(), body)?;
        Ok(true)
    }

    fn context_track_uris(&self, context_uri: &str) -> BackendResult<Vec<String>> {
        if context_uri == LIKED_CONTEXT
            || is_collection_context(context_uri)
            || context_uri == "spotify:collection"
        {
            let mut uris = Vec::new();
            let mut offset = 0u32;
            loop {
                let value = self.api(
                    "GET",
                    &format!("/me/tracks?limit=50&offset={offset}"),
                    None,
                )?;
                let items = value
                    .get("items")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                let count = items.len();
                for entry in &items {
                    if let Some(uri) = entry
                        .get("track")
                        .and_then(|track| track.get("uri"))
                        .and_then(Value::as_str)
                    {
                        if !uri.is_empty() {
                            uris.push(uri.to_string());
                        }
                    }
                }
                offset += count as u32;
                let has_next = value.get("next").is_some_and(|next| !next.is_null());
                let total = value.get("total").and_then(Value::as_u64);
                if count == 0
                    || !has_next
                    || total.is_some_and(|total| offset as u64 >= total)
                {
                    break;
                }
            }
            return Ok(uris);
        }
        if let Some(id) = context_uri.strip_prefix("spotify:playlist:") {
            let mut uris = Vec::new();
            let mut offset = 0u32;
            match self.fetch_playlist_uris(id, &mut uris, &mut offset) {
                Ok(()) => return Ok(uris),
                Err(error) => {
                    // Fall back to the cached detail payload when the items
                    // endpoint is unavailable for this playlist.
                    if let Ok(detail) = self.detail("playlist", Some(id)) {
                        let cached: Vec<String> = detail
                            .tracks
                            .into_iter()
                            .map(|track| track.uri)
                            .filter(|uri| !uri.is_empty())
                            .collect();
                        if !cached.is_empty() {
                            return Ok(cached);
                        }
                    }
                    return Err(error);
                }
            }
        }
        if let Some(id) = context_uri.strip_prefix("spotify:album:") {
            let mut uris = Vec::new();
            let mut offset = 0u32;
            loop {
                let value = self.api(
                    "GET",
                    &format!(
                        "/albums/{}/tracks?limit=50&offset={offset}",
                        encode_component(id)
                    ),
                    None,
                )?;
                let items = value
                    .get("items")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                let count = items.len();
                for item in &items {
                    if let Some(uri) = item.get("uri").and_then(Value::as_str) {
                        if !uri.is_empty() {
                            uris.push(uri.to_string());
                        }
                    }
                }
                offset += count as u32;
                let has_next = value.get("next").is_some_and(|next| !next.is_null());
                let total = value.get("total").and_then(Value::as_u64);
                if count == 0
                    || !has_next
                    || total.is_some_and(|total| offset as u64 >= total)
                {
                    break;
                }
            }
            return Ok(uris);
        }
        if let Some(id) = context_uri.strip_prefix("spotify:artist:") {
            let value = self.api(
                "GET",
                &format!(
                    "/artists/{}/top-tracks?market=from_token",
                    encode_component(id)
                ),
                None,
            )?;
            return Ok(value
                .get("tracks")
                .and_then(Value::as_array)
                .map(|tracks| {
                    tracks
                        .iter()
                        .filter_map(|track| track.get("uri").and_then(Value::as_str))
                        .filter(|uri| !uri.is_empty())
                        .map(ToOwned::to_owned)
                        .collect()
                })
                .unwrap_or_default());
        }
        Ok(Vec::new())
    }

    fn fetch_playlist_uris(
        &self,
        id: &str,
        uris: &mut Vec<String>,
        offset: &mut u32,
    ) -> BackendResult<()> {
        loop {
            let value = self.api(
                "GET",
                &format!(
                    "/playlists/{}/items?limit=100&offset={}",
                    encode_component(id),
                    *offset
                ),
                None,
            )?;
            let items = value
                .get("items")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let count = items.len();
            for entry in &items {
                let item = entry.get("item").or_else(|| entry.get("track"));
                let Some(item) = item else { continue };
                let is_local = item
                    .get("is_local")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                    || entry
                        .get("is_local")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                let kind = item
                    .get("type")
                    .and_then(Value::as_str)
                    .unwrap_or("track");
                if is_local || kind != "track" {
                    continue;
                }
                let uri = item.get("uri").and_then(Value::as_str).unwrap_or_default();
                if uri.starts_with("spotify:track:") {
                    uris.push(uri.to_string());
                }
            }
            *offset += count as u32;
            let has_next = value.get("next").is_some_and(|next| !next.is_null());
            let total = value.get("total").and_then(Value::as_u64);
            if count == 0
                || !has_next
                || total.is_some_and(|total| *offset as u64 >= total)
            {
                break;
            }
        }
        Ok(())
    }

    pub fn previous(&self) -> BackendResult<()> {
        let _transport = self.lock_transport();
        match self.api("POST", "/me/player/previous", None) {
            Ok(_) => Ok(()),
            Err(error) if error.is_restriction_violated() => {
                // Spotify returns 403 Restriction violated when there is no
                // previous item; restarting the current track is the expected
                // player behaviour in that case.
                match self.api("PUT", "/me/player/seek?position_ms=0", None) {
                    Ok(_) => Ok(()),
                    Err(seek_error) if seek_error.is_restriction_violated() => Ok(()),
                    Err(seek_error) => Err(seek_error),
                }
            }
            Err(error) => Err(error),
        }
    }

    pub fn shuffle(&self, state: bool) -> BackendResult<()> {
        let _transport = self.lock_transport();
        self.api("PUT", &format!("/me/player/shuffle?state={state}"), None).map(|_| ())
    }

    pub fn repeat(&self, state: &str) -> BackendResult<()> {
        let _transport = self.lock_transport();
        self.api("PUT", &format!("/me/player/repeat?state={}", encode_component(state)), None).map(|_| ())
    }

    pub fn seek(&self, position_ms: u64) -> BackendResult<()> {
        let _transport = self.lock_transport();
        self.api("PUT", &format!("/me/player/seek?position_ms={position_ms}"), None).map(|_| ())
    }

    pub fn set_volume(&self, volume: u32) -> BackendResult<()> {
        let _transport = self.lock_transport();
        self.api("PUT", &format!("/me/player/volume?volume_percent={}", volume.min(100)), None).map(|_| ())
    }

    pub fn transfer(&self, device_id: &str) -> BackendResult<()> {
        self.api(
            "PUT",
            "/me/player",
            Some(&json!({ "device_ids": [device_id], "play": false })),
        )
        .map(|_| ())
    }

    pub fn list_css(&self, kind: &str) -> BackendResult<Vec<CssFile>> {
        css::list(&self.config_dir, kind)
    }

    pub fn open_css_folder(&self, kind: &str) -> BackendResult<()> {
        css::open_folder(&self.config_dir, kind)
    }
}

fn config_root() -> PathBuf {
    dirs::config_dir()
        .or_else(|| dirs::home_dir().map(|home| home.join(".config")))
        .unwrap_or_else(|| std::env::temp_dir().join("spruce-config"))
        .join("spruce")
}

fn token_path(root: &Path) -> PathBuf {
    root.join("token.json")
}

fn config_path(root: &Path) -> PathBuf {
    root.join("config.json")
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

fn load_token(root: &Path) -> Option<Token> {
    serde_json::from_str(&fs::read_to_string(token_path(root)).ok()?).ok()
}

fn persist_token(root: &Path, token: &Token) -> BackendResult<()> {
    let encoded = serde_json::to_string_pretty(token)
        .map_err(|error| BackendError::storage(error.to_string()))?;
    write_atomic(&token_path(root), &encoded, true)
}

fn spotifast_client_id() -> Option<String> {
    let path = dirs::config_dir()?.join("spotifast").join("settings.json");
    let value: Value = serde_json::from_str(&fs::read_to_string(path).ok()?).ok()?;
    value
        .get("web_client_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(ToOwned::to_owned)
}

fn effective_client_id(root: &Path) -> Option<String> {
    let configured = fs::read_to_string(config_path(root))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|value| value.get("client_id")?.as_str().map(ToOwned::to_owned));
    configured
        .map(|id| id.trim().to_string())
        .filter(|id| !id.is_empty())
        .or_else(spotifast_client_id)
}

fn spotify_error_message(text: &str) -> String {
    if let Ok(value) = serde_json::from_str::<Value>(text) {
        let message = value
            .pointer("/error/message")
            .and_then(Value::as_str)
            .or_else(|| value.get("error").and_then(Value::as_str))
            .or_else(|| value.get("error_description").and_then(Value::as_str));
        if let Some(message) = message {
            return message.to_string();
        }
    }
    let trimmed = text.trim();
    if trimmed.is_empty() {
        "Unknown error".to_string()
    } else if trimmed.chars().count() > 300 {
        format!("{}…", trimmed.chars().take(300).collect::<String>())
    } else {
        trimmed.to_string()
    }
}

fn parse_token_response(text: &str, previous: Option<&Token>) -> BackendResult<Token> {
    let parsed: TokenResponse = serde_json::from_str(text)
        .map_err(|error| BackendError::auth(format!("Bad token response: {error}")))?;
    Ok(Token {
        access_token: parsed.access_token,
        refresh_token: parsed
            .refresh_token
            .or_else(|| previous.and_then(|token| token.refresh_token.clone())),
        expires_at: now_secs().saturating_add(parsed.expires_in),
    })
}

fn is_collection_context(uri: &str) -> bool {
    uri.ends_with(":collection")
}

fn next_uri_in_list(uris: &[String], current_uri: &str, repeat_context: bool) -> Option<String> {
    let position = uris.iter().position(|uri| uri == current_uri)?;
    if position + 1 < uris.len() {
        Some(uris[position + 1].clone())
    } else if repeat_context && !uris.is_empty() {
        Some(uris[0].clone())
    } else {
        None
    }
}

fn is_transient_status(status: reqwest::StatusCode) -> bool {
    matches!(status.as_u16(), 500 | 502 | 503 | 504)
}

fn is_transient_error(error: &reqwest::Error) -> bool {
    error.is_timeout() || error.is_connect() || error.is_request() || error.is_body()
}

fn retry_delay(retry_index: u32) -> Duration {
    let factor = 1u64 << retry_index.min(2);
    Duration::from_millis(RETRY_BASE_DELAY_MS * factor)
}

fn interpret_response(response: reqwest::blocking::Response) -> BackendResult<Value> {
    let status = response.status();
    let text = response.text().unwrap_or_default();
    if status.is_success() {
        if status == reqwest::StatusCode::NO_CONTENT || text.trim().is_empty() {
            return Ok(Value::Null);
        }
        return Ok(serde_json::from_str::<Value>(&text).unwrap_or_else(|_| Value::String(text)));
    }
    Err(BackendError::api(
        status.as_u16(),
        spotify_error_message(&text),
    ))
}

fn random_string(len: usize) -> String {
    rand::thread_rng()
        .sample_iter(&Alphanumeric)
        .take(len)
        .map(char::from)
        .collect()
}

fn encode_component(value: &str) -> String {
    url::form_urlencoded::byte_serialize(value.as_bytes()).collect()
}

fn respond(stream: &mut TcpStream, status: &str, body: &str) {
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn callback_page(title: &str, message: &str) -> String {
    let title = escape_html(title);
    let message = escape_html(message);
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>{title}</title><style>body{{margin:0;min-height:100vh;display:grid;place-items:center;background:#141414;color:#eeeeee;font-family:ui-monospace,monospace}}main{{max-width:34rem;padding:2.25rem;border:1px solid #303030;border-radius:12px;text-align:center}}h1{{color:#1db954;margin-top:0;font-size:1.4rem}}p{{color:#bebebe;line-height:1.5;margin-bottom:0}}</style></head><body><main><h1>{title}</h1><p>{message}</p></main></body></html>"
    )
}

fn reject_callback(stream: &mut TcpStream, status: &str, title: &str, message: &str, error: String) -> BackendResult<String> {
    respond(stream, status, &callback_page(title, message));
    Err(BackendError::auth(error))
}

fn wait_for_code(listener: TcpListener, expected_state: &str) -> BackendResult<String> {
    let deadline = Instant::now() + Duration::from_secs(180);
    listener
        .set_nonblocking(true)
        .map_err(|error| BackendError::auth(error.to_string()))?;
    loop {
        if Instant::now() >= deadline {
            return Err(BackendError::auth("Sign-in timed out. Please try again."));
        }
        match listener.accept() {
            Ok((mut stream, _)) => {
                stream.set_read_timeout(Some(Duration::from_secs(2))).ok();
                let mut buffer = [0u8; 8192];
                let read = stream.read(&mut buffer).unwrap_or(0);
                let request = String::from_utf8_lossy(&buffer[..read]);
                let path = request.lines().next().unwrap_or("").split_whitespace().nth(1).unwrap_or("/");
                if !path.starts_with("/login") {
                    respond(&mut stream, "404 Not Found", "<html><body>Not found</body></html>");
                    continue;
                }
                let query: HashMap<String, String> = Url::parse(&format!("http://127.0.0.1:8989{path}"))
                    .map(|url| url.query_pairs().into_owned().collect())
                    .unwrap_or_default();
                if let Some(error) = query.get("error") {
                    return reject_callback(
                        &mut stream,
                        "200 OK",
                        "Sign-in cancelled",
                        "Spotify did not authorize Spruce. You can close this tab and try again.",
                        format!("Spotify sign-in was denied ({error})."),
                    );
                }
                let Some(code) = query.get("code").cloned() else {
                    return reject_callback(
                        &mut stream,
                        "400 Bad Request",
                        "Missing code",
                        "This page did not include a Spotify authorization code. Return to Spruce and try again.",
                        "The sign-in callback did not include a code.".to_string(),
                    );
                };
                if query.get("state").map(String::as_str) != Some(expected_state) {
                    return reject_callback(
                        &mut stream,
                        "400 Bad Request",
                        "State mismatch",
                        "The sign-in response did not match this session. Return to Spruce and try again.",
                        "Sign-in state did not match. Please try again.".to_string(),
                    );
                }
                respond(
                    &mut stream,
                    "200 OK",
                    &callback_page(
                        "Signed in",
                        "Spruce is connected to Spotify. You can close this tab and return to the app.",
                    ),
                );
                return Ok(code);
            }
            Err(ref error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(40));
            }
            Err(error) => return Err(BackendError::auth(format!("Sign-in listener failed: {error}"))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transient_statuses_are_server_and_gateway_errors_only() {
        for code in [500, 502, 503, 504] {
            let status = reqwest::StatusCode::from_u16(code).unwrap();
            assert!(is_transient_status(status), "expected {code} to be transient");
        }
        for code in [200, 204, 400, 401, 403, 404, 429] {
            let status = reqwest::StatusCode::from_u16(code).unwrap();
            assert!(!is_transient_status(status), "expected {code} not to be transient");
        }
    }

    #[test]
    fn next_uri_follows_playlist_order_and_wraps_only_on_repeat_context() {
        let uris = vec![
            "spotify:track:a".to_string(),
            "spotify:track:b".to_string(),
            "spotify:track:c".to_string(),
        ];
        assert_eq!(
            next_uri_in_list(&uris, "spotify:track:a", false).as_deref(),
            Some("spotify:track:b")
        );
        assert_eq!(
            next_uri_in_list(&uris, "spotify:track:b", true).as_deref(),
            Some("spotify:track:c")
        );
        assert_eq!(next_uri_in_list(&uris, "spotify:track:c", false), None);
        assert_eq!(
            next_uri_in_list(&uris, "spotify:track:c", true).as_deref(),
            Some("spotify:track:a")
        );
        assert_eq!(next_uri_in_list(&uris, "spotify:track:missing", true), None);
        assert!(is_collection_context("spotify:user:abc:collection"));
        assert!(!is_collection_context("spotify:playlist:abc"));
    }

    #[test]
    fn retry_delay_backs_off_and_stays_bounded() {
        assert_eq!(retry_delay(0), Duration::from_millis(200));
        assert_eq!(retry_delay(1), Duration::from_millis(400));
        assert_eq!(retry_delay(2), Duration::from_millis(800));
        assert_eq!(retry_delay(10), Duration::from_millis(800));
    }

    #[test]
    fn network_errors_are_classified_for_retry() {
        let client = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(2))
            .build()
            .expect("build test client");
        let builder_error = client
            .get("not-a-valid-url")
            .send()
            .expect_err("invalid url should fail");
        assert!(!is_transient_error(&builder_error));

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback port");
        let addr = listener.local_addr().expect("loopback address");
        drop(listener);
        let connect_error = client
            .get(format!("http://{addr}/"))
            .send()
            .expect_err("closed port should fail");
        assert!(is_transient_error(&connect_error));
    }
}
