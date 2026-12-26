#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/local-env.sh
cargo build --locked --offline --release --lib
app=dist/macOS/RustReel.app
mkdir -p "$app/Contents/"{MacOS,Resources} .local/ui
cp macos/Info.plist "$app/Contents/"
swiftc -swift-version 5 -target "$(uname -m)-apple-macosx15.0" -module-cache-path "$CLANG_MODULE_CACHE_PATH" -import-objc-header macos/Bridge.h -O -whole-module-optimization macos/*.swift "$CARGO_TARGET_DIR/release/librustreel.a" -o "$app/Contents/MacOS/RustReel"
if [ "${RR_RENDER:-0}" = 1 ]; then
  "$app/Contents/MacOS/RustReel" --render "$PWD/.local/ui"
  cp .local/ui/icon.png docs/icon.png
  cp .local/ui/dashboard.png docs/macOS.png
  for image in logo dark done banner capsule; do cp ".local/ui/$image.png" "docs/$image.png"; done
fi
setdir=.local/ui/RustReel.iconset
mkdir -p "$setdir"
for side in 16 32 128 256 512;do
  for scale in 1 2;do
    dim=$((side*scale))
    suffix=''
    if [ "$scale" = 2 ];then suffix=@2x;fi
    sips -z "$dim" "$dim" docs/icon.png --out "$setdir/icon_${side}x${side}${suffix}.png" >/dev/null
  done
done
iconutil --convert icns -o "$app/Contents/Resources/RustReel.icns" "$setdir"
# Remove AppleDouble sidecars only from this generated bundle on exFAT.
clean_bundle() { find "$app" -type f -name '._*' -delete; }
clean_bundle
codesign --force --sign - --timestamp=none "$app"
clean_bundle
codesign --verify --strict --verbose=2 "$app"
