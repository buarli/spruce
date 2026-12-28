#!/usr/bin/env bash
# Install the native Spruce desktop client from the spruce/ directory.
set -euo pipefail

repo_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
cd "$repo_dir/spruce"
cargo build --release
./install.sh
