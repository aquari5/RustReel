# Source from the checkout root to keep the toolchain and caches on this volume.
# Use an isolated home only when the checkout has a self-contained Rust toolchain.
# Users with rustup need their existing HOME and RUSTUP_HOME to find the compiler.
if [ -x "$PWD/.local/rust/bin/cargo" ]; then
  export HOME="$PWD/.local/home" RUSTUP_HOME="$PWD/.local/rustup"
fi
export R="$PWD" TMPDIR="$PWD/.local/tmp/" TMP="$PWD/.local/tmp" TEMP="$PWD/.local/tmp"
export XDG_CACHE_HOME="$PWD/.local/cache" XDG_CONFIG_HOME="$PWD/.local/config" XDG_DATA_HOME="$PWD/.local/share"
export CARGO_HOME="$PWD/.local/cargo" CARGO_TARGET_DIR="$PWD/.local/target"
export CLANG_MODULE_CACHE_PATH="$PWD/.local/clang" SWIFT_MODULECACHE_PATH="$PWD/.local/swift"
export PYTHONDONTWRITEBYTECODE=1 COPYFILE_DISABLE=1 GIT_CONFIG_NOSYSTEM=1
export PATH="$PWD/.local/rust/bin:$PATH"
mkdir -p "$TMPDIR" "$PWD/.local/home" "$CLANG_MODULE_CACHE_PATH" "$SWIFT_MODULECACHE_PATH"
