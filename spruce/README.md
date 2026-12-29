# Spruce

A native desktop Spotify client written in **Rust** with **GPUI** (Zed's
GPU-accelerated UI framework), with Spicetify-style **CSS theming**: plain CSS
theme files and toggleable snippets read from disk.

No webview, no JavaScript, no Tauri — one Rust codebase handles networking,
local caching, CSS parsing and the Soloist local playback process.

## What it does

- Spotify OAuth sign-in with PKCE (uses your own Spotify developer Client ID;
  Spruce prefills the one saved from previous Spruce/Spotifast sessions).
- Browse recently played tracks, playlists and Liked Songs.
- Search songs, playlists, albums and artists.
- Playlist, album, artist and Liked Songs pages with back/forward navigation.
- Playback controls through Spotify Connect: play/pause, previous/next, seek,
  shuffle, repeat, volume/mute, and device transfer. Playback plays on an active
  Spotify device, including the embedded **Spruce** local device. The progress
  and volume sliders support click-and-drag scrubbing with throttled API
  updates. Press **Space** anywhere in Spruce (outside a text field) to
  pause or resume playback.
- Queue songs with **+ Queue** on any track row; the **Queue** page shows the
  currently playing track and upcoming songs, supports play-now on queued
  tracks, and refreshes manually or when playback advances. Upcoming songs can
  be removed (locally hidden and auto-skipped when their turn arrives, because
  Spotify's Web API has no queue-delete endpoint).
- Three-dot / right-click track menus with **Play now**, **Add to queue**,
  **Remove from queue** (queue rows), **Go to artist**, **Go to album**, and
  **Copy song link**.
- **Jump back in controls**: recently played tracks are deduplicated, so a
  song played several times only appears once. Remove individual rows (the X
  button or track menu) or **Clear all** the whole section. Dismissals are
  stored locally because Spotify's Web API has no recently-played delete
  endpoint; replaying a hidden song makes it eligible again.
- **Recommended playlists and favourite artists**: each has its own Home
  section and sidebar page. Favourite artists come from followed/top artists
  when those scopes are available, otherwise they are ranked from liked songs,
  saved albums and listening history. Recommended playlists match those artists
  against Spotify's catalog. Both lists are cached locally.
- **Hide discovery**: **Settings → Content** has toggles for
  **Show recommendations** and **Show favourite artists**, persisted across
  restarts. Hiding them removes their Home sections, sidebar entries and pages.
- **Context-aware skip**: when Spotify's queue is empty, pressing Skip advances
  to the next song in the playlist, album, artist, or Liked Songs collection
  that is currently playing (wrapping at the end when repeat-context is on).
- **MPRIS2 D-Bus player** (`org.mpris.MediaPlayer2.spruce`) so Quickshell's
  QML/Qt media widgets, the darknight-qs bar/dashboard/lock screen, desktop
  media keys and other MPRIS clients show the current Spruce track and can
  play/pause, skip, seek, shuffle and change repeat mode.
- Clean monochrome SVG icons throughout the GPUI interface, with the Geist
  typeface for a consistent modern look matching Quickshell.
- Transparent retry with bounded exponential backoff for transient Spotify
  `500`/`502`/`503`/`504` and network errors, so brief gateway failures do not
  surface as error toasts.
- Real Spotify artwork for playlists, albums, artists, tracks and the current
  player, fetched through GPUI's HTTP client and cached; gradient tiles are used
  as fallback when artwork is missing or unavailable.
- On launch, the player restores the last played track paused at the saved
  position; playback progress is persisted while playing and when pausing or
  seeking. If Spotify auto-resumes the embedded local device on reconnect,
  Spruce pauses it again, and pressing Play wakes the device if needed and
  resumes that track from the saved position. Cache writes run silently in the
  background to avoid UI repaint stalls, and detail-page **Reload** bypasses
  cached playlist/album data.
- Animated GPUI interface with a slide-in **Settings** drawer for content
  toggles, themes, snippets and local playback.
- Theme system:
  - `~/.config/spruce/themes/*.css` — full themes.
  - `~/.config/spruce/snippets/*.css` — small add-ons you can toggle.
  - Built-in **System24 Spotify** theme (black/grey TUI style + Spotify green,
    JetBrains Mono) and **Default** theme.
  - CSS variables are parsed into the UI palette (`--bg`, `--panel`, `--text`,
    `--accent`, `--radius`, and friends).
  - Expand, edit or add CSS files, then press **Reload CSS** in the drawer.

## Install

Prebuilt binaries are published on GitHub, so installing the latest Spruce
does **not** require Rust or a rebuild. On Linux x86_64, run:

```sh
curl -fsSL https://raw.githubusercontent.com/buarli/spruce/main/install.sh | bash
```

The installer downloads the latest release archive and `SHA256SUMS` from
[GitHub Releases](https://github.com/buarli/spruce/releases/latest), verifies
the checksum, installs `spruce` to `~/.local/bin`, and writes the desktop
launcher and icon under `~/.local/share`.

Set `SPRUCE_VERSION=v0.2.0` to install a specific version, or
`SPRUCE_INSTALL_DIR="$HOME/bin"` to choose a different binary location.
The prebuilt binary targets Linux x86_64 with Wayland or X11 and needs the
usual `libxcb`/`libxkbcommon` runtime libraries.

## Build from source

Requirements: Rust (via `~/.cargo/bin`) and the standard GPUI Linux build
dependencies (Vulkan/GL, Wayland or X11, fontconfig, clang, `libxkbcommon` and
`libxcb` development packages). No Node.js or WebKitGTK is needed.

```sh
cd spruce
cargo build --release --locked
./target/release/spruce
```

To install the binary you just built, along with a desktop launcher, into
`~/.local`:

```sh
./install.sh
```

The Hyprland keybind and autostart entries launch `spruce` from
`~/.local/bin/app-launch`.

## Signing in

Spruce uses the redirect URI:

```
http://127.0.0.1:8989/login
```

If you already used Spruce or Spotifast on this computer, Spruce automatically
prefills your saved Client ID. Otherwise create a Spotify app in the developer
dashboard, add that redirect URI, tick **Web API**, and paste the Client ID on
the login screen.

The sign-in token is stored in `~/.config/spruce/token.json` with user-only
permissions (`0600`). Use **Sign out** in Spruce to remove it.

## Local playback

Spruce embeds Spotify's official **Soloist** player as a local Spotify Connect
device named **Spruce** (`6f1a2b3c-4d5e-4f60-8a7b-9c0d1e2f3a4b`). The player
binary is downloaded from Spotify's CDN on first use and stored under
`~/.local/share/spruce/soloist/`.

To enable it, add your personal Soloist key (from
<https://developer.spotify.com/dashboard/soloist>) in **Settings → Local
playback**, or save it to `~/.config/spruce/soloist-key` (`0600`). On first
launch, Soloist waits for pairing: open the Spotify desktop app, sign in to the
same account, and choose **Spruce** under **Connect → Devices**. The session is
saved under `~/.config/spruce/soloist/` and restored automatically on later
launches.

Once ready, Spruce prefers its local device for playback; device selection,
play/pause, seek, shuffle/repeat and volume/mute go through the Spotify Web API
to the embedded Soloist process. Playback on another Connect device still works
from the device menu.

## Layout

```
spruce/
├── Cargo.toml
├── src/
│   ├── main.rs           # GPUI application entry point
│   ├── backend/
│   │   ├── core.rs       # OAuth PKCE, Spotify Web API, cache, local control
│   │   ├── error.rs      # Typed BackendError/BackendResult
│   │   ├── models.rs     # API data models and parsers
│   │   ├── css.rs        # Theme/snippet files under ~/.config/spruce
│   │   ├── local.rs      # Embedded Soloist local playback manager
│   │   └── mpris.rs      # MPRIS2 D-Bus player service for Quickshell/Qt
│   └── ui/
│       ├── app.rs        # SpruceApp state, construction, Render/Drop
│       ├── app/
│       │   ├── components.rs # Shared cards, covers, buttons, helpers
│       │   ├── tasks.rs  # Background tasks, request generations, cancel tokens
│       │   ├── auth.rs   # Login/sign out
│       │   ├── state.rs  # Palette, theme, cache snapshot, toasts
│       │   ├── navigation.rs # Search, history, detail loading
│       │   ├── library.rs # Home/recent refresh and cache persistence
│       │   ├── playback.rs # Playback commands and optimistic updates
│       │   ├── playback_sync.rs # Playback polling, ticker, MPRIS sync
│       │   ├── transport.rs # Seek, progress drag, volume/mute
│       │   ├── queue.rs  # Queue refresh and tombstone removal
│       │   ├── mpris_sync.rs # MPRIS state and command handling
│       │   ├── settings.rs # Themes, snippets, Soloist, drawer
│       │   └── views/    # Login, shell, sidebar/topbar, home, search, library, queue, detail, rows, player, bars, menus, drawer
│       ├── http_client.rs # reqwest-backed GPUI HTTP client for artwork
│       ├── icons.rs      # Monochrome inline-SVG icon set
│       ├── input.rs      # Single-line text input element
│       └── theme.rs      # CSS variable -> palette parser
├── assets/
│   ├── themes/           # Seeded CSS themes
│   ├── snippets/         # Seeded CSS snippets
│   └── icons/spruce.png
└── install.sh
```
