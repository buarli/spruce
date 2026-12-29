#!/usr/bin/env bash
# Install the latest prebuilt Spruce release. No Rust toolchain or rebuild needed.
#
# Usage:
#   curl -fsSL https://raw.githubusercontent.com/buarli/spruce/main/install.sh | bash
#
# Environment overrides:
#   SPRUCE_VERSION      Release tag to install (default: latest), e.g. v0.2.0
#   SPRUCE_INSTALL_DIR  Directory for the spruce binary (default: ~/.local/bin)
#   SPRUCE_REPO         GitHub repository to download from (default: buarli/spruce)
set -euo pipefail

repo="${SPRUCE_REPO:-buarli/spruce}"
version="${SPRUCE_VERSION:-latest}"
bin_dir="${SPRUCE_INSTALL_DIR:-$HOME/.local/bin}"
data_dir="${XDG_DATA_HOME:-$HOME/.local/share}"
app_dir="${data_dir}/applications"
icon_dir="${data_dir}/icons/hicolor/128x128/apps"

fail() {
  printf 'Error: %s\n' "$*" >&2
  exit 1
}

case "$(uname -s)" in
  Linux) ;;
  *)
    fail "Prebuilt Spruce binaries are currently available for Linux only. Build from source instead: https://github.com/${repo}#build-from-source"
    ;;
esac

case "$(uname -m)" in
  x86_64 | amd64)
    asset="spruce-linux-x86_64.tar.gz"
    ;;
  *)
    fail "No prebuilt Spruce binary for $(uname -m). Build from source instead: https://github.com/${repo}#build-from-source"
    ;;
esac

if command -v curl >/dev/null 2>&1; then
  download() { curl -fsSL --retry 3 --connect-timeout 20 -o "$2" "$1"; }
elif command -v wget >/dev/null 2>&1; then
  download() { wget -q --tries=3 --timeout=20 -O "$2" "$1"; }
else
  fail "curl or wget is required to download Spruce."
fi

if [[ "${version}" == "latest" ]]; then
  base_url="https://github.com/${repo}/releases/latest/download"
  label="latest release"
else
  [[ "${version}" == v* ]] || version="v${version}"
  base_url="https://github.com/${repo}/releases/download/${version}"
  label="${version}"
fi

tmpdir="$(mktemp -d "${TMPDIR:-/tmp}/spruce-install.XXXXXX")"
new_bin="${bin_dir}/.spruce.new.$$"
new_icon="${icon_dir}/.spruce.png.new.$$"
new_desktop="${app_dir}/.spruce.desktop.new.$$"
cleanup() {
  rm -rf "${tmpdir}" "${new_bin}" "${new_icon}" "${new_desktop}"
}
trap cleanup EXIT

echo "Downloading Spruce (${label})..."
if ! download "${base_url}/${asset}" "${tmpdir}/${asset}"; then
  fail "Could not download ${asset} (${label}). Check your connection and that the release exists: https://github.com/${repo}/releases"
fi

if download "${base_url}/SHA256SUMS" "${tmpdir}/SHA256SUMS" 2>/dev/null; then
  if command -v sha256sum >/dev/null 2>&1; then
    (cd "${tmpdir}" && awk -v asset="${asset}" '$2 == asset' SHA256SUMS | sha256sum -c - >/dev/null) \
      || fail "Checksum verification failed for ${asset}."
  elif command -v shasum >/dev/null 2>&1; then
    (cd "${tmpdir}" && awk -v asset="${asset}" '$2 == asset' SHA256SUMS | shasum -a 256 -c - >/dev/null) \
      || fail "Checksum verification failed for ${asset}."
  fi
else
  echo "Warning: release checksums unavailable; skipping verification." >&2
fi

tar -xzf "${tmpdir}/${asset}" -C "${tmpdir}"
[[ -x "${tmpdir}/spruce" ]] || fail "Archive did not contain a spruce executable."
[[ -f "${tmpdir}/spruce.png" ]] || fail "Archive did not contain the Spruce icon."

mkdir -p "${bin_dir}" "${app_dir}" "${icon_dir}"
install -m 755 "${tmpdir}/spruce" "${new_bin}"
mv -f "${new_bin}" "${bin_dir}/spruce"
install -m 644 "${tmpdir}/spruce.png" "${new_icon}"
mv -f "${new_icon}" "${icon_dir}/spruce.png"

cat > "${new_desktop}" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Spruce
Comment=A native GPUI Spotify desktop client
Exec="${bin_dir}/spruce"
Icon=spruce
Terminal=false
Categories=AudioVideo;Audio;Player;
Keywords=spotify;music;player;
StartupNotify=true
StartupWMClass=spruce
DESKTOP
chmod 644 "${new_desktop}"
mv -f "${new_desktop}" "${app_dir}/spruce.desktop"

update-desktop-database "${app_dir}" >/dev/null 2>&1 || true

echo "Installed Spruce (${label}) to ${bin_dir}/spruce"
echo "Desktop launcher: ${app_dir}/spruce.desktop"
case ":${PATH}:" in
  *":${bin_dir}:"*) ;;
  *) echo "Note: ${bin_dir} is not in your PATH. Run: ${bin_dir}/spruce" ;;
esac
