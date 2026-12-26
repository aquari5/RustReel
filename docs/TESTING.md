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

The test shows a small animated window twice. Its capture filter checks both process ID and window ID. It uses no microphone or system audio, leaves the clipboard alone and writes test data to `.local/`. The script exercises both shortcut modes through the controller, decodes the clips, checks timestamps and tests export on generated video with AAC audio.

## Example alpha run

The macOS window test recorded a synthetic 1920 × 1080 animation for about 2.2 seconds at each frame rate setting. The two output files contained 66 and 121 frames. Both decoded successfully. Capture is variable frame rate.

| Generated input | Original | Target | Output | Content checked |
|---|---:|---:|---:|---|
| 720p · 2 seconds | 783,325 B | 440,000 B | 363,877 B | 60 frames and AAC |
| 1080p · 10 seconds | 25,028,730 B | 5,000,000 B | 4,460,875 B | 300 frames and AAC |

The 440 kB target is test-only. Compression is lossy. These examples verify file size, duration, frame count and audio track presence. They do not measure visual fidelity or performance relative to other recorders.

## Manual test matrix

- Verify prompts on first launch, cancellation, permission denial and retry.
- Capture a moving test window. Stop by button and then by shortcut. Play the entire result, paste into a file-aware application and check the recorded boundaries.
- On macOS, test displays with different scaling, audio sources separately and together, the recording controls, hold-to-record mode and an export too large for the requested limit.
- On Windows, test closing or resizing the selected window and launching with the shortcut already in use.
- On Linux, test GNOME and KDE with a live portal, including cancellation, interrupted streams and missing clipboard helpers.

Live audio capture, recording other applications, physical keyboard shortcuts and destination-specific paste behavior still require hands-on verification. Windows and Linux runtime tests are outstanding.
