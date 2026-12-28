#!/usr/bin/env bash
# Install Spruce into ~/.local/bin and add a desktop launcher.
set -euo pipefail

repo_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
bin_dir="${HOME}/.local/bin"
app_dir="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
icon_dir="${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor/128x128/apps"
binary="${repo_dir}/target/release/spruce"

if [[ ! -x "$binary" ]]; then
  echo "Build Spruce first: (cd \"$repo_dir\" && cargo build --release)" >&2
  exit 1
fi

mkdir -p "$bin_dir" "$app_dir" "$icon_dir"
install -m 755 "$binary" "$bin_dir/spruce"
install -m 644 "$repo_dir/assets/icons/spruce.png" "$icon_dir/spruce.png"

cat > "$app_dir/spruce.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Spruce
Comment=A native GPUI Spotify desktop client
Exec="${bin_dir}/spruce"
Icon=spruce
Terminal=false
Categories=AudioVideo;Audio;Player;
Keywords=spruce;spotify;music;player;
StartupNotify=true
StartupWMClass=spruce
DESKTOP
chmod 644 "$app_dir/spruce.desktop"

update-desktop-database "$app_dir" >/dev/null 2>&1 || true
echo "Installed Spruce to ${bin_dir}/spruce and ${app_dir}/spruce.desktop"
