#!/bin/bash
# Native build for the current Linux host.
set -euo pipefail
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR="$PWD/.local/native-linux"
export CARGO_HOME="$PWD/.local/native-cargo"
export TMPDIR="$PWD/.local/tmp"
mkdir -p "$TMPDIR" dist/Linux
cargo build --manifest-path linux/Cargo.toml --release --locked --offline
cp "$CARGO_TARGET_DIR/release/rustreel-linux" dist/Linux/rustreel
chmod +x dist/Linux/rustreel
