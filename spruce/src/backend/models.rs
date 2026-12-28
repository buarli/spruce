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

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    pub uri: String,
    pub description: String,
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
    pub supports_volume: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Playback {
    pub is_playing: bool,
    pub progress_ms: u64,
    pub shuffle_state: bool,
    pub repeat_state: String,
    pub device: Option<Device>,
    pub item: Option<Track>,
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
    pub eyebrow: String,
    pub subtitle: String,
    pub image: Option<String>,
    pub context_uri: Option<String>,
    pub total_tracks: u64,
    pub tracks: Vec<Track>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct HomeData {
    pub profile: Option<Profile>,
    pub playlists: Vec<Playlist>,
    pub recently_played: Vec<Track>,
    pub playback: Option<Playback>,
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
        None
    } else {
        Some(images[preferred.min(images.len() - 1)].url.clone())
    }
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
        description: text(value, "description"),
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
        supports_volume: value
            .get("supports_volume")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    })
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
