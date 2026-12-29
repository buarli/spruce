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

## Install

Prebuilt releases are published on GitHub, so you do **not** need Rust or a
compiler to install Spruce. On Linux x86_64, run:

```sh
curl -fsSL https://raw.githubusercontent.com/buarli/spruce/main/install.sh | bash
```

The installer downloads the latest release from
[GitHub Releases](https://github.com/buarli/spruce/releases/latest), verifies
its SHA-256 checksum, installs the `spruce` binary to `~/.local/bin`, and adds
the app icon and desktop launcher.

- Install a specific version: `curl -fsSL https://raw.githubusercontent.com/buarli/spruce/main/install.sh | SPRUCE_VERSION=v0.2.0 bash`
- Install somewhere else: `curl -fsSL https://raw.githubusercontent.com/buarli/spruce/main/install.sh | SPRUCE_INSTALL_DIR="$HOME/bin" bash`
- Or download the archive directly from [Releases](https://github.com/buarli/spruce/releases/latest).

The prebuilt binary is for Linux x86_64 with Wayland or X11 (the usual desktop
libraries `libxcb` and `libxkbcommon` are required at runtime). Releases are
built automatically from version tags by
[`.github/workflows/release.yml`](.github/workflows/release.yml).

## Build from source

For development, or on platforms without a prebuilt release:

```sh
cd spruce
cargo build --release --locked
./install.sh
./target/release/spruce
```

Requires Rust and the GPUI Linux build dependencies (Wayland/X11, fontconfig,
clang, `libxkbcommon` and `libxcb` development packages). To install the binary
you just built, run `spruce/install.sh` after `cargo build --release`.

See [`spruce/README.md`](spruce/README.md) for sign-in, theming and local
playback details.

## Legacy Spotifast theme

`themes/System24 Spotify.json` is the original Spotifast palette, kept for
reference. Spotifast is superseded by Spruce.
