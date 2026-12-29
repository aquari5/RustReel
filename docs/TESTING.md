# Testing RustReel

## Automated checks

From the repository root, run the Rust tests and Linux adapter logic tests. The latter use Python standard-library doubles for GTK, D-Bus and GStreamer.

```sh
cargo test --locked --offline
cargo test --locked --offline --manifest-path linux/Cargo.toml
python3 -B tests/linux_ui.py -v
```

On a Mac with a graphical session, the additional media checks require FFmpeg with libx264 and ffprobe.

```sh
bash scripts/export-test.sh
```

The toolbar test sends events to the app's own controls. It checks audio toggles, source changes, the position of the clip and error rows, Options, closing, reopening and Escape. The media test then shows a small animated window twice. Its capture filter checks both process ID and window ID. It uses no microphone or system audio, leaves the clipboard alone and writes test data to `.local/`. The script exercises both shortcut modes through the controller, decodes the clips, checks timestamps and tests export on generated video with AAC audio.

The audio regression test checks silent video, stereo, two tracks, an offset track and a high-bitrate input. It verifies timestamps, frame counts and the size cap, decodes the result, and compares AAC packet hashes. For compatible mono or stereo AAC at 44.1 or 48 kHz, the exporter can copy the original packets when each track fits its 128 kb/s budget. Other audio goes through the encoder.

## macOS alpha reference

The macOS window test recorded a synthetic 1920 × 1080 animation for about 2.2 seconds at each frame rate setting. The two output files contained 66 and 121 frames. Both decoded successfully. Capture is variable frame rate.

| Generated input | Original | Target | Output | Content checked |
|---|---:|---:|---:|---|
| 720p · 2 seconds | 783,325 B | 440,000 B | 363,877 B | 60 frames and AAC |
| 1080p · 10 seconds | 25,028,730 B | 5,000,000 B | 4,460,875 B | 300 frames and AAC |

The 440 kB target is test-only. Compression is lossy. These examples verify file size, duration, frame count and audio track presence. They do not measure visual fidelity or performance relative to other recorders.

## Windows and Linux

The [toolbar verification run](https://github.com/aquari5/RustReel/actions/runs/52025508419) passed on Windows x64 and Ubuntu x64 with X11. The new toolbar has not been exercised on a Wayland compositor.

[Desktop checks](../.github/workflows/desktop.yml) runs the Windows and Linux integration tests on disposable x64 hosts. [Benchmark results](BENCHMARKS.md) include frame counts, timings, file sizes, CPU and memory. No real desktop or microphone samples are committed or uploaded.

### Windows

The native tests create an opaque animated test window, capture the window and an interior region, then close the MP4s and parse their movie headers. A second test feeds generated BGRA frames and PCM into the same Media Foundation sink and exercises the 5 MB target. An independent FFmpeg decoder checks motion, upper and lower color markers, audio duration and both test tones. An offscreen layout test draws the Win32 controls in light and dark mode. A PowerShell test launches the shipping executable, checks both toolbar heights, toggles audio, changes a menu preference, selects a region by dragging, records, verifies the file clipboard and dismisses the clip row.

```powershell
cargo test --locked --manifest-path windows/Cargo.toml
```

The default command omits desktop capture. Use the Desktop checks workflow for the interactive Windows tests. The synthetic media-only test can also run separately on a Windows machine with Media Foundation.

```powershell
cargo test --release --locked --manifest-path windows/Cargo.toml native_media -- --ignored --nocapture
```

To time just the Windows CPU scaler on synthetic BGRA frames, run the release benchmark.

```powershell
cargo test --release --locked --manifest-path windows/Cargo.toml measure_scaling -- --ignored --nocapture
```

### Linux

In a disposable Ubuntu session, install the packages from [Build](BUILD.md#linux) and the extra packages from the Linux job. The harness creates a private Xvfb screen, Openbox session, PulseAudio devices, D-Bus session and X clipboard. It renders the toolbar and options, exercises the source menu and checks the clip row expands and collapses. It records a moving window, validates all four audio combinations and uses a high-detail pattern to exercise actual re-encoding. An application started in the test harness uses the same embedded adapter and Rust IPC as the shipping client.

```sh
RUSTREEL_BENCH=1 bash scripts/test-linux-desktop.sh
/usr/bin/python3 -B tests/linux_encoder.py
```

The encoder comparison runs without a display and uses about 1.4 GB of temporary space under `.local/tmp`. It prints one `ENCODER` row per trial. The X11 script compares the old and current presets on the same display in alternating order. It writes JSON lines to `.local/desktop-tests/Linux/measurements.jsonl`. Its working directories and test media live under `.local/`. X11 is tested by the hosted Linux job. The Wayland test runs separately inside a disposable graphical VM. Set up an isolated 1280 × 720 Sway session, the ScreenCast portal, a moving video test source, and the same two virtual audio sources used in the X11 script. Use the virtual display in the picker. The desktop test uses a real file clipboard and a real portal grant, so run it only in the dedicated test session.

```sh
RUSTREEL_TEST_DESKTOP=1 RUSTREEL_BENCH=1 cargo test --release --locked \
  --manifest-path linux/Cargo.toml desktop -- --ignored --nocapture
```

## Remaining hardware and compatibility checks

- Verify prompts on first launch, cancellation, permission denial and retry.
- Capture a moving test window. Stop by button and then by shortcut. Play the entire result, paste into a file-aware application and check the recorded boundaries.
- On macOS, test displays with different scaling, audio sources separately and together, the recording controls, hold-to-record mode and an export too large for the requested limit.
- On Windows, test closing or resizing the selected window and launching with the shortcut already in use.
- On Linux, test GNOME and KDE with a live GlobalShortcuts portal, including remapping, cancellation, interrupted streams and missing clipboard helpers.

Virtual audio endpoints validate routing on Linux. Windows CI validates mixing, PCM input, AAC output and error handling without a physical WASAPI device. Hardware-specific capture, actual microphone permission prompts, a physical keyboard and pasting into individual third-party applications still need hands-on verification.
