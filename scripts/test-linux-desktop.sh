#!/bin/bash
# Integration harness for disposable Linux sessions with a private Xvfb screen.
set -euo pipefail
cd "$(dirname "$0")/.."
project=$PWD
export CARGO_TARGET_DIR="$project/.local/native-linux"
export CARGO_HOME="$project/.local/native-cargo"
export TMPDIR="$project/.local/tmp"
mkdir -p "$TMPDIR" "$project/.local/desktop-tests/Linux"
if [[ "${1-}" != "--inside" ]]; then
    # Resolve the toolchain before changing HOME (rustup may be a proxy).
    export RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}"
    # Keep PulseAudio, D-Bus, the clipboard and X11 entirely in this test session.
    runtime=$(mktemp -d "$TMPDIR/desktop.XXXXXX")
    export XDG_RUNTIME_DIR="$runtime" HOME="$runtime" XDG_CONFIG_HOME="$runtime/config"
    export XDG_CACHE_HOME="$runtime/cache" XDG_DATA_HOME="$runtime/data" NO_AT_BRIDGE=1
    export XAUTHORITY="$runtime/xauth"
    export PULSE_RUNTIME_PATH="$runtime/pulse"
    mkdir -m700 "$PULSE_RUNTIME_PATH"
    unset WAYLAND_DISPLAY DISPLAY DBUS_SESSION_BUS_ADDRESS PULSE_SERVER
    test_bin=$(cargo test --release --no-run --offline --locked --manifest-path linux/Cargo.toml \
        --message-format=json | python3 -c 'import json,sys; print(next(v["executable"] for v in map(json.loads,sys.stdin) if v.get("executable")))')
    export RUSTREEL_TEST_BINARY="$test_bin"
    export RUSTREEL_TEST_DESKTOP=1 RUSTREEL_SHARE_CHECK=1
    exec dbus-run-session -- xvfb-run -a -s '-screen 0 1920x1080x24' bash "$0" --inside
fi
test "$RUSTREEL_TEST_DESKTOP" = 1
openbox >"$XDG_RUNTIME_DIR/openbox.log" 2>&1 &
wm=$!
pulseaudio --start --exit-idle-time=-1
export PULSE_SERVER="unix:$PULSE_RUNTIME_PATH/native"
pactl load-module module-null-sink sink_name=rr_out
pactl load-module module-null-sink sink_name=rr_input
pactl load-module module-remap-source master=rr_input.monitor source_name=rr_mic
pactl set-default-sink rr_out
pactl set-default-source rr_mic
gst-launch-1.0 -q audiotestsrc is-live=true freq=440 ! pulsesink device=rr_out buffer-time=40000 &
a=$!
gst-launch-1.0 -q audiotestsrc is-live=true freq=880 ! pulsesink device=rr_input buffer-time=40000 &
b=$!
gst-launch-1.0 -q videotestsrc is-live=true pattern=ball ! video/x-raw,width=800,height=450,framerate=60/1 ! videoconvert ! ximagesink &
v=$!
trap 'kill "$v" "$a" "$b" "$wm" 2>/dev/null || true; pulseaudio -k || true' EXIT
sleep 2.5
timeout 240 "$RUSTREEL_TEST_BINARY" --ignored --nocapture --test-threads=1
