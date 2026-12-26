#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/local-env.sh
cargo build --offline --release --lib
swiftc -D SELF_TEST -swift-version 5 -target "$(uname -m)-apple-macosx15.0" -module-cache-path "$CLANG_MODULE_CACHE_PATH" -import-objc-header macos/Bridge.h -O -whole-module-optimization macos/*.swift "$CARGO_TARGET_DIR/release/librustreel.a" -o .local/rr-smoke
.local/rr-smoke --toolbar-test
for fps in 30 60;do
 RR_FPS=$fps .local/rr-smoke | tee ".local/smoke-$fps.log"
 video=$(sed -n 's/^FILE //p' ".local/smoke-$fps.log")
 if command -v ffprobe >/dev/null;then
  ffprobe -v error -show_entries stream=codec_type,codec_name,width,height,nb_frames,duration -of compact "$video"
  ffmpeg -loglevel error -xerror -i "$video" -an -fps_mode passthrough -enc_time_base demux -f null -
 fi
done
