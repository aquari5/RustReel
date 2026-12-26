#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/local-env.sh
if command -v ffmpeg >/dev/null && command -v ffprobe >/dev/null;then
  export RUSTREEL_TEST_MP4="$PWD/.local/tests/ruch.mp4"
  mkdir -p .local/tests
  ffmpeg -loglevel error -y -f lavfi -i testsrc2=size=1280x720:rate=30 -f lavfi -i sine=frequency=600 -t 2 -c:v libx264 -pix_fmt yuv420p -c:a aac -movflags +faststart "$RUSTREEL_TEST_MP4"
  ffprobe -v error -show_entries stream=codec_name,nb_frames -of compact "$RUSTREEL_TEST_MP4"
fi
cargo test --locked --offline
