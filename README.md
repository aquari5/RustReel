<p align="center">
  <img src="docs/banner.png" width="100%" alt="RustReel — Record. Copy. Paste.">
</p>

<p align="center">
  <a href="https://github.com/aquari5/RustReel/actions/workflows/build.yml"><img alt="Build status" src="https://github.com/aquari5/RustReel/actions/workflows/build.yml/badge.svg"></a>
  <a href="LICENSE"><img alt="MIT license" src="https://img.shields.io/badge/license-MIT-303036"></a>
  <a href="https://github.com/aquari5/RustReel/releases"><img alt="Alpha releases" src="https://img.shields.io/badge/release-alpha-ff6935"></a>
</p>

**RustReel is a local screen recorder for short clips.** Show a bug, a design change or a quick walkthrough. Record a window, stop, then paste the MP4 into a chat or issue that accepts files. RustReel keeps the recording on your computer. It has no accounts, upload service or analytics.

[Download the alpha](https://github.com/aquari5/RustReel/releases) · [Build from source](docs/BUILD.md) · [Report a bug](https://github.com/aquari5/RustReel/issues/new)

## Your first clip

1. Extract the package into a writable folder and launch RustReel.
2. Pick a source. On macOS, click **Record**. On Windows and Linux, recording starts after you confirm the system picker.
3. Stop with the recording controls or **Ctrl + Shift + R**. On Linux, restore the window first.
4. Paste with **⌘V** on macOS or **Ctrl + V** on Windows and Linux. If the destination does not accept file pastes, use **Open recordings** and drag the MP4 into it.

<p align="center">
  <img src="docs/macOS.png" width="43%" alt="macOS controls for source, audio, cursor, size and frame rate">
  &nbsp;&nbsp;
  <img src="docs/done.png" width="43%" alt="A completed clip with playback, clipboard and Finder controls">
</p>
<p align="center"><em>macOS interface with example clip details</em></p>

## Platform support

| Feature | macOS 15+ · Apple silicon | Windows x64 | Linux x64 |
|---|---|---|---|
| Capture | Display, window, region | Display or window | Sources offered by the desktop portal |
| Audio | System and microphone, both opt-in | Video only | Video only |
| Start and stop | Global shortcut, hold to record, menu bar | Global shortcut and system picker | Shortcut in the focused window |
| Clipboard | File reference, optional | File reference | Optional, via wl-copy or xclip |
| File size target | 5, 10, 25 or 50 MB | — | — |
| Current testing | Window capture and export tested on hardware | Experimental | Experimental |

Windows needs Windows Graphics Capture and a working H.264 encoder. Resizing the captured window ends the current clip. Linux needs Python, GTK, PipeWire, a ScreenCast portal and GStreamer. See [runtime setup and limitations](docs/BUILD.md#linux) before launching.

## Recording on a Mac

<p align="left"><img src="docs/capsule.png" width="205" alt="Floating recording controls showing duration, size and stop"></p>

- Grant **Screen & System Audio Recording** access when prompted. Reopen RustReel if macOS asks. Microphone permission is only requested when you enable that input.
- Pick **Display**, **Window** or **Region**. Use the source row to change your selection. Press Esc to cancel a region selection.
- Open **•••** for hold-to-record mode, the floating controls and automatic copying. Closing the window keeps the recorder in the menu bar. **⌘Q** quits.
- Choose **No limit** to skip extra encoding. With a target selected, RustReel keeps the original and creates a smaller `.share.mp4` only if needed. If the copy cannot fit, RustReel preserves the original and leaves the clipboard unchanged.
- The 30 and 60 fps settings are ceilings. Actual frame delivery depends on the source. Resolution presets cap the longer edge without upscaling.

## Where your clips go

Every clip gets a new directory inside `Recordings/` next to the executable or Mac app. A `.partial.mp4` suffix means the recording did not finish. Recovery is not guaranteed. Keep the drive connected until saving and pasting are complete.

Clipboard operations point to the local file. Other apps with clipboard access may see the reference. Review the clip before sending it, especially when recording system audio. On macOS, quality and shortcut preferences are saved in `RustReel.json` beside the app.

## Development

The [Rust core](src/lib.rs) manages recording state, filenames, MP4 structure checks and export budgets. The [Mac app](macos/) uses SwiftUI, AppKit, ScreenCaptureKit and AVFoundation. The [Windows app](windows/) uses Rust, Win32 and windows-capture. The [Linux launcher](linux/) runs an embedded Python adapter for GTK, the ScreenCast portal and GStreamer.

See the [build guide](docs/BUILD.md) and [test notes](docs/TESTING.md). For bug reports, include the OS, desktop environment, capture source, steps and expected result. Please use synthetic examples and remove private information.

## License

[MIT](LICENSE). Third-party dependencies retain their respective licenses.
