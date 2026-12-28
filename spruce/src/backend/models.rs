use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Image {
    pub url: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Artist {
    pub id: String,
    pub name: String,
    pub images: Vec<Image>,
    pub genres: Vec<String>,
    pub followers: u64,
}

impl Artist {
    /// Stable identity used to deduplicate artists across lists and caches.
    pub fn key(&self) -> String {
        if !self.id.is_empty() {
            self.id.clone()
        } else {
            format!("name:{}", self.name.trim().to_lowercase())
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Album {
    pub id: String,
    pub name: String,
    pub uri: String,
    pub release_date: String,
    pub images: Vec<Image>,
    pub artists: Vec<Artist>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Track {
    pub id: String,
    pub name: String,
    pub uri: String,
    pub duration_ms: u64,
    pub artists: Vec<Artist>,
    pub album: Option<Album>,
}

impl Track {
    /// Stable identity used to deduplicate tracks across lists and caches.
    pub fn key(&self) -> String {
        if !self.uri.is_empty() {
            self.uri.clone()
        } else {
            format!("id:{}", self.id)
        }
    }

    pub fn artist_line(&self) -> String {
        let names: Vec<&str> = self
            .artists
            .iter()
            .map(|artist| artist.name.as_str())
            .filter(|name| !name.is_empty())
            .collect();
        if names.is_empty() {
            "Unknown artist".to_string()
        } else {
            names.join(", ")
        }
    }
}

fn default_true() -> bool {
    true
}

/// Keeps the first occurrence of each artist while preserving order.
pub fn dedupe_artists(
    artists: impl IntoIterator<Item = Artist>,
    limit: Option<usize>,
) -> Vec<Artist> {
    let mut seen = std::collections::HashSet::new();
    let mut unique = Vec::new();
    for artist in artists {
        if artist.name.trim().is_empty() && artist.id.trim().is_empty() {
            continue;
        }
        if !seen.insert(artist.key()) {
            continue;
        }
        unique.push(artist);
        if limit.is_some_and(|limit| unique.len() >= limit) {
            break;
        }
    }
    unique
}

/// Ranks artists from liked tracks and saved albums by how often they appear.
/// Liked tracks carry double weight so favourites outrank one-off album
/// features. The order is deterministic: score first, then first appearance.
pub fn rank_artists_from_library(
    liked: &[Track],
    albums: &[Album],
    limit: usize,
) -> Vec<Artist> {
    let mut scores: HashMap<String, usize> = HashMap::new();
    let mut artists: HashMap<String, Artist> = HashMap::new();
    let mut order: Vec<String> = Vec::new();
    let mut add = |artist: &Artist, weight: usize| {
        if artist.name.trim().is_empty() && artist.id.trim().is_empty() {
            return;
        }
        let key = artist.key();
        if !scores.contains_key(&key) {
            order.push(key.clone());
            artists.insert(key.clone(), artist.clone());
        }
        *scores.entry(key).or_insert(0) += weight;
    };
    for track in liked {
        for artist in &track.artists {
            add(artist, 2);
        }
    }
    for album in albums {
        for artist in &album.artists {
            add(artist, 1);
        }
    }
    let mut ranked: Vec<(usize, usize, Artist)> = order
        .into_iter()
        .enumerate()
        .filter_map(|(index, key)| {
            let artist = artists.remove(&key)?;
            let score = *scores.get(&key).unwrap_or(&0);
            Some((score, index, artist))
        })
        .collect();
    ranked.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    ranked
        .into_iter()
        .take(limit)
        .map(|(_, _, artist)| artist)
        .collect()
}

fn contains_bounded(haystack: &str, needle: &str) -> bool {
    let mut start = 0;
    while let Some(position) = haystack[start..].find(needle) {
        let index = start + position;
        let before = haystack[..index].chars().next_back();
        let after = haystack[index + needle.len()..].chars().next();
        let before_ok = before.is_none_or(|c| !c.is_ascii_alphanumeric());
        let after_ok = after.is_none_or(|c| !c.is_ascii_alphanumeric());
        if before_ok && after_ok {
            return true;
        }
        start = index + needle.len().max(1);
    }
    false
}

/// Returns true when a playlist title or description mentions the artist.
/// The complete artist name is matched first, then significant words such as
/// "Tobu" in "Tobu Playlist" while ignoring short filler words.
pub fn playlist_matches_artist(name: &str, description: &str, artist_name: &str) -> bool {
    let artist = artist_name.trim().to_lowercase();
    if artist.is_empty() {
        return false;
    }
    let haystack = format!("{name} {description}").to_lowercase();
    if contains_bounded(&haystack, &artist) {
        return true;
    }
    let tokens: Vec<String> = artist
        .split(|c: char| !c.is_alphanumeric())
        .filter(|token| token.len() >= 3)
        .filter(|token| {
            !matches!(
                *token,
                "the" | "and" | "for" | "with" | "from" | "feat" | "featuring"
            )
        })
        .map(ToOwned::to_owned)
        .collect();
    if tokens.is_empty() {
        return false;
    }
    let words: Vec<&str> = haystack
        .split(|c: char| !c.is_alphanumeric())
        .collect();
    tokens
        .iter()
        .all(|token| words.iter().any(|word| word == token))
}

/// Keeps the first occurrence of each track while preserving playlist order.
pub fn dedupe_tracks(
    tracks: impl IntoIterator<Item = Track>,
    limit: Option<usize>,
) -> Vec<Track> {
    // Track identity is URI-first so reordered lists still collapse repeats.
    let mut seen = std::collections::HashSet::new();
    let mut unique = Vec::new();
    for track in tracks {
        if !seen.insert(track.key()) {
            continue;
        }
        unique.push(track);
        if limit.is_some_and(|limit| unique.len() >= limit) {
            break;
        }
    }
    unique
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    pub uri: String,
    pub owner: String,
    pub images: Vec<Image>,
    pub total_tracks: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Profile {
    pub id: String,
    pub display_name: String,
    pub email: String,
    pub images: Vec<Image>,
}

impl Profile {
    pub fn name(&self) -> &str {
        if self.display_name.is_empty() {
            &self.id
        } else {
            &self.display_name
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub is_active: bool,
    pub volume_percent: Option<u32>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Playback {
    pub is_playing: bool,
    pub progress_ms: u64,
    pub shuffle_state: bool,
    pub repeat_state: String,
    pub device: Option<Device>,
    pub item: Option<Track>,
    /// Spotify playback context (playlist, album, artist, collection) when known.
    #[serde(default)]
    pub context_uri: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SearchResults {
    pub tracks: Vec<Track>,
    pub playlists: Vec<Playlist>,
    pub albums: Vec<Album>,
    pub artists: Vec<Artist>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct DetailData {
    pub kind: String,
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub image: Option<String>,
    pub context_uri: Option<String>,
    pub tracks: Vec<Track>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct QueueData {
    pub currently_playing: Option<Track>,
    pub queue: Vec<Track>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct HomeData {
    pub profile: Option<Profile>,
    pub playlists: Vec<Playlist>,
    pub recently_played: Vec<Track>,
    pub playback: Option<Playback>,
    #[serde(default)]
    pub recommended_playlists: Vec<Playlist>,
    #[serde(default)]
    pub favourite_artists: Vec<Artist>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CacheData {
    pub profile: Option<Profile>,
    pub playlists: Vec<Playlist>,
    pub recently_played: Vec<Track>,
    pub playback: Option<Playback>,
    pub selected_theme: String,
    pub enabled_snippets: Vec<String>,
    pub preferred_device_id: Option<String>,
    /// Tracks hidden from Jump back in (recently played) locally.
    #[serde(default)]
    pub dismissed_recent: Vec<String>,
    #[serde(default)]
    pub recommended_playlists: Vec<Playlist>,
    #[serde(default)]
    pub favourite_artists: Vec<Artist>,
    #[serde(default = "default_true")]
    pub show_recommendations: bool,
    #[serde(default = "default_true")]
    pub show_favourites: bool,
}

impl Default for CacheData {
    fn default() -> Self {
        Self {
            profile: None,
            playlists: Vec::new(),
            recently_played: Vec::new(),
            playback: None,
            selected_theme: "System24 Spotify".to_string(),
            enabled_snippets: Vec::new(),
            preferred_device_id: None,
            dismissed_recent: Vec::new(),
            recommended_playlists: Vec::new(),
            favourite_artists: Vec::new(),
            show_recommendations: true,
            show_favourites: true,
        }
    }
}

pub fn text(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

pub fn images(value: &Value) -> Vec<Image> {
    value
        .get("images")
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| entry.get("url").and_then(Value::as_str))
                .filter(|url| !url.is_empty())
                .map(|url| Image {
                    url: url.to_string(),
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn pick_image(images: &[Image], preferred: usize) -> Option<String> {
    if images.is_empty() {
        return None;
    }
    let index = preferred.min(images.len() - 1);
    if !images[index].url.trim().is_empty() {
        return Some(images[index].url.clone());
    }
    images
        .iter()
        .find(|image| !image.url.trim().is_empty())
        .map(|image| image.url.clone())
}

pub fn id(value: &Value) -> String {
    value
        .get("id")
        .and_then(Value::as_str)
        .or_else(|| {
            value
                .get("uri")
                .and_then(Value::as_str)
                .and_then(|uri| uri.rsplit(':').next())
        })
        .unwrap_or_default()
        .to_string()
}

pub fn parse_artists(value: &Value) -> Vec<Artist> {
    value
        .get("artists")
        .and_then(Value::as_array)
        .map(|entries| entries.iter().map(parse_artist).collect())
        .unwrap_or_default()
}

pub fn parse_artist(value: &Value) -> Artist {
    Artist {
        id: id(value),
        name: text(value, "name"),
        images: images(value),
        genres: value
            .get("genres")
            .and_then(Value::as_array)
            .map(|genres| {
                genres
                    .iter()
                    .filter_map(Value::as_str)
                    .map(ToOwned::to_owned)
                    .collect()
            })
            .unwrap_or_default(),
        followers: value
            .pointer("/followers/total")
            .and_then(Value::as_u64)
            .unwrap_or(0),
    }
}

pub fn parse_album(value: &Value) -> Album {
    Album {
        id: id(value),
        name: text(value, "name"),
        uri: text(value, "uri"),
        release_date: text(value, "release_date"),
        images: images(value),
        artists: parse_artists(value),
    }
}

pub fn parse_track(value: &Value) -> Option<Track> {
    if !value.is_object() {
        return None;
    }
    let name = text(value, "name");
    if name.is_empty() {
        return None;
    }
    Some(Track {
        id: id(value),
        name,
        uri: text(value, "uri"),
        duration_ms: value
            .get("duration_ms")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        artists: parse_artists(value),
        album: value
            .get("album")
            .filter(|album| album.is_object())
            .map(parse_album),
    })
}

pub fn parse_playlist(value: &Value) -> Option<Playlist> {
    if !value.is_object() {
        return None;
    }
    let name = text(value, "name");
    if name.is_empty() {
        return None;
    }
    let total_tracks = value
        .pointer("/items/total")
        .or_else(|| value.pointer("/tracks/total"))
        .and_then(Value::as_u64)
        .unwrap_or_else(|| {
            value
                .pointer("/tracks/items")
                .and_then(Value::as_array)
                .map(|entries| entries.len() as u64)
                .unwrap_or(0)
        });
    Some(Playlist {
        id: id(value),
        name,
        uri: text(value, "uri"),
        owner: value
            .get("owner")
            .map(|owner| text(owner, "display_name"))
            .unwrap_or_default(),
        images: images(value),
        total_tracks,
    })
}

pub fn parse_profile(value: &Value) -> Profile {
    Profile {
        id: id(value),
        display_name: text(value, "display_name"),
        email: text(value, "email"),
        images: images(value),
    }
}

pub fn parse_device(value: &Value) -> Option<Device> {
    let device_id = text(value, "id");
    if device_id.is_empty() {
        return None;
    }
    Some(Device {
        id: device_id,
        name: text(value, "name"),
        kind: text(value, "type"),
        is_active: value
            .get("is_active")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        volume_percent: value
            .get("volume_percent")
            .and_then(Value::as_u64)
            .map(|value| value as u32),
    })
}

pub fn parse_queue(value: &Value) -> QueueData {
    QueueData {
        currently_playing: value.get("currently_playing").and_then(parse_track),
        queue: value
            .get("queue")
            .and_then(Value::as_array)
            .map(|items| items.iter().filter_map(parse_track).collect())
            .unwrap_or_default(),
    }
}

pub fn parse_playback(value: &Value) -> Option<Playback> {
    if !value.is_object() {
        return None;
    }
    Some(Playback {
        is_playing: value
            .get("is_playing")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        progress_ms: value
            .get("progress_ms")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        shuffle_state: value
            .get("shuffle_state")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        repeat_state: text(value, "repeat_state"),
        device: value.get("device").and_then(parse_device),
        item: value.get("item").and_then(parse_track),
        context_uri: value
            .get("context")
            .and_then(|context| context.get("uri"))
            .and_then(Value::as_str)
            .filter(|uri| !uri.is_empty())
            .map(ToOwned::to_owned),
    })
}

pub fn parse_search(value: &Value) -> SearchResults {
    let items = |key: &str| -> Vec<&Value> {
        value
            .pointer(&format!("/{key}/items"))
            .and_then(Value::as_array)
            .map(|entries| entries.iter().collect())
            .unwrap_or_default()
    };
    SearchResults {
        tracks: items("tracks").into_iter().filter_map(parse_track).collect(),
        playlists: items("playlists")
            .into_iter()
            .filter_map(parse_playlist)
            .collect(),
        albums: items("albums")
            .into_iter()
            .map(parse_album)
            .filter(|album| !album.name.is_empty())
            .collect(),
        artists: items("artists")
            .into_iter()
            .map(parse_artist)
            .filter(|artist| !artist.name.is_empty())
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_queue_with_current_and_upcoming_tracks() {
        let value = json!({
            "currently_playing": {
                "id": "track-1",
                "name": "Current Song",
                "uri": "spotify:track:track-1",
                "duration_ms": 123000,
                "artists": [{ "id": "artist-1", "name": "Artist One" }],
                "album": {
                    "id": "album-1",
                    "name": "Album One",
                    "uri": "spotify:album:album-1",
                    "images": [{ "url": "https://example.test/cover.jpg" }]
                }
            },
            "queue": [
                {
                    "id": "track-2",
                    "name": "Up Next",
                    "uri": "spotify:track:track-2",
                    "duration_ms": 90000,
                    "artists": [{ "id": "artist-2", "name": "Artist Two" }]
                },
                { "name": "" },
                { "name": "Episode without track id", "uri": "spotify:episode:ep-1" }
            ]
        });

        let queue = parse_queue(&value);
        let current = queue.currently_playing.expect("currently playing track");
        assert_eq!(current.id, "track-1");
        assert_eq!(current.name, "Current Song");
        assert_eq!(current.artist_line(), "Artist One");
        assert_eq!(
            pick_image(&current.album.expect("album").images, 0).as_deref(),
            Some("https://example.test/cover.jpg")
        );
        assert_eq!(queue.queue.len(), 2);
        assert_eq!(queue.queue[0].name, "Up Next");
        assert_eq!(queue.queue[0].artist_line(), "Artist Two");
        assert_eq!(queue.queue[1].id, "ep-1");
    }

    #[test]
    fn parses_empty_queue() {
        let queue = parse_queue(&json!({ "currently_playing": null, "queue": [] }));
        assert!(queue.currently_playing.is_none());
        assert!(queue.queue.is_empty());
    }

    #[test]
    fn parses_playback_context_and_old_cache_entries() {
        let value = json!({
            "is_playing": true,
            "progress_ms": 42000,
            "repeat_state": "context",
            "context": {
                "type": "playlist",
                "uri": "spotify:playlist:abc"
            },
            "item": {
                "id": "track-1",
                "name": "Current Song",
                "uri": "spotify:track:track-1",
                "artists": [{ "id": "artist-1", "name": "Artist One" }]
            }
        });
        let playback = parse_playback(&value).expect("playback");
        assert_eq!(playback.context_uri.as_deref(), Some("spotify:playlist:abc"));
        assert_eq!(playback.repeat_state, "context");

        let old_cache: Playback = serde_json::from_value(json!({
            "is_playing": false,
            "progress_ms": 0,
            "shuffle_state": false,
            "repeat_state": "off",
            "device": null,
            "item": null
        }))
        .expect("older cache without context");
        assert!(old_cache.context_uri.is_none());

        let old_cache: CacheData = serde_json::from_value(json!({
            "profile": null,
            "playlists": [],
            "recently_played": [],
            "playback": null,
            "selected_theme": "System24 Spotify",
            "enabled_snippets": [],
            "preferred_device_id": null
        }))
        .expect("older cache without dismissed_recent");
        assert!(old_cache.dismissed_recent.is_empty());
        assert!(old_cache.recommended_playlists.is_empty());
        assert!(old_cache.favourite_artists.is_empty());
        assert!(old_cache.show_recommendations);
        assert!(old_cache.show_favourites);
    }

    #[test]
    fn deduplicates_tracks_preserving_order_and_limit() {
        let track = |id: &str, uri: &str| Track {
            id: id.to_string(),
            name: format!("Track {id}"),
            uri: uri.to_string(),
            ..Track::default()
        };
        let tracks = vec![
            track("a", "spotify:track:a"),
            track("b", "spotify:track:b"),
            track("a-repeat", "spotify:track:a"),
            track("c", ""),
            track("c", ""),
            track("d", "spotify:track:d"),
        ];
        let unique = dedupe_tracks(tracks.clone(), None);
        let ids: Vec<&str> = unique.iter().map(|track| track.id.as_str()).collect();
        assert_eq!(ids, ["a", "b", "c", "d"]);

        let limited = dedupe_tracks(tracks, Some(2));
        assert_eq!(limited.len(), 2);
        assert_eq!(limited[0].id, "a");
        assert_eq!(limited[1].id, "b");
    }

    #[test]
    fn ranks_and_dedupes_favourite_artists() {
        let artist = |id: &str, name: &str| Artist {
            id: id.to_string(),
            name: name.to_string(),
            ..Artist::default()
        };
        let track = |artists: Vec<Artist>| Track {
            artists,
            ..Track::default()
        };
        let album = |artists: Vec<Artist>| Album {
            artists,
            ..Album::default()
        };
        let liked = vec![
            track(vec![artist("a1", "Alpha"), artist("a2", "Beta")]),
            track(vec![artist("a1", "Alpha")]),
            track(vec![artist("a3", "Gamma")]),
        ];
        let albums = vec![
            album(vec![artist("a2", "Beta")]),
            album(vec![artist("a1", "Alpha")]),
            album(vec![artist("a4", "Delta")]),
        ];
        let ranked = rank_artists_from_library(&liked, &albums, 3);
        let names: Vec<&str> = ranked.iter().map(|artist| artist.name.as_str()).collect();
        assert_eq!(names, ["Alpha", "Beta", "Gamma"]);

        let deduped = dedupe_artists(
            vec![
                artist("a1", "Alpha"),
                Artist {
                    id: String::new(),
                    name: "Solo".to_string(),
                    ..Artist::default()
                },
                Artist {
                    id: String::new(),
                    name: "solo".to_string(),
                    ..Artist::default()
                },
            ],
            None,
        );
        assert_eq!(deduped.len(), 2);
    }

    #[test]
    fn matches_playlist_titles_to_artists() {
        assert!(playlist_matches_artist("Tobu Playlist", "", "Tobu"));
        assert!(playlist_matches_artist(
            "THE BEAT GARDEN全曲",
            "",
            "THE BEAT GARDEN"
        ));
        assert!(playlist_matches_artist(
            "All Attack on Titan openings",
            "Featuring Linked Horizon",
            "Linked Horizon"
        ));
        assert!(playlist_matches_artist("Aimer essentials", "", "Aimer"));
        assert!(!playlist_matches_artist(
            "Valorant/Radiant aimers playlist",
            "",
            "Aimer"
        ));
        assert!(!playlist_matches_artist("Random mix", "", ""));
    }
}
