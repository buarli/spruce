<img src="assets/icon.svg" width="64" height="64" alt="">

# Spruce

Spruce is a native desktop Spotify client written in **Rust** with **GPUI**
(Zed's GPU-accelerated UI framework). The application lives in
[`spruce/`](spruce/README.md) and replaces the old Tauri/Spotifast setup.

- `spruce/src/backend/` — OAuth PKCE, Spotify Web API, local cache, CSS
  theme/snippet files, and the embedded Soloist local player.
- `spruce/src/ui/` — GPUI interface (home, search, library, details, player,
  animated Themes & CSS drawer, monochrome SVG icon set).
- `spruce/src/backend/mpris.rs` — MPRIS2 D-Bus service so Quickshell (QML/Qt)
  media widgets and desktop media controls show and control Spruce playback.
- `spruce/assets/themes/System24 Spotify.css` — System24 Spotify ported to the
  CSS theme format.

## Build and install

```sh
cd spruce
cargo build --release
./install.sh
./target/release/spruce
```

See [`spruce/README.md`](spruce/README.md) for sign-in, theming and local
playback details.

## Legacy Spotifast theme

`themes/System24 Spotify.json` is the original Spotifast palette, kept for
reference. Spotifast is superseded by Spruce.
