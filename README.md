<p align="center">
  <img src="docs/banner.png" width="100%" alt="RustReel — Record. Copy. Paste.">
</p>

<p align="center">
  <a href="https://github.com/aquari5/RustReel/actions/workflows/build.yml"><img alt="Build status" src="https://github.com/aquari5/RustReel/actions/workflows/build.yml/badge.svg"></a>
  <a href="LICENSE"><img alt="MIT license" src="https://img.shields.io/badge/license-MIT-303036"></a>
  <a href="https://github.com/aquari5/RustReel/releases"><img alt="Alpha releases" src="https://img.shields.io/badge/release-alpha-ff6935"></a>
</p>

**RustReel is a local screen recorder for short clips.** Show a bug, a design change or a quick walkthrough. Record a window, stop, then paste the MP4 into a chat or issue that accepts files. RustReel keeps the recording on your computer. It has no accounts, upload service or analytics.

**Desktop preview.** This branch includes the new Windows and Linux controls. The published alpha predates these changes. [Native test results and benchmarks](docs/BENCHMARKS.md) cover the preview.

[Download the alpha](https://github.com/aquari5/RustReel/releases) · [Build from source](docs/BUILD.md) · [Report a bug](https://github.com/aquari5/RustReel/issues/new)

## Your first clip

1. Extract the package into a writable folder and launch RustReel.
2. Select **Display**, **Window** or **Region**. Choose a source, then click **Record**. A desktop portal may first request permission to share the source.
3. Stop with the recording controls or **Ctrl + Shift + R**. On Wayland, set a global shortcut under **•••** where supported, or restore the window and press **Stop**.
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
| Capture | Display, window, region | Display, window, region | Display, window, region on X11. Wayland source availability depends on the portal |
| Sound | System and microphone | WASAPI loopback and microphone | Default output monitor and microphone via PulseAudio or PipeWire Pulse |
| Trigger | Toggle or hold | Toggle or hold | X11 key grab, Wayland GlobalShortcuts portal or focused window |
| Controls | Menu bar and timer | Notification icon and timer | X11 tray if supported. Timer where it fits outside the selected area |
| MP4 output | H.264, optional AAC | H.264, optional AAC | H.264, optional AAC |
| File actions | Copy, play, reveal | Copy, play, reveal | Copy, play, reveal |
| Size targets | 5, 10, 25 or 50 MB | 5, 10, 25 or 50 MB | 5, 10, 25 or 50 MB |

## Windows and Linux

- Choose **720p**, **1080p**, **1440p** or **4K**. The longest edge is capped at 1280, 1920, 2560 or 3840 pixels. Small sources keep their size, rounded down to even dimensions. Choose a 30 or 60 fps ceiling. A repeated frame adds no new visual detail.
- System audio and microphone are separate, opt-in switches. They start off every launch. Enabling both mixes them into one stereo track. The cursor switch is independent.
- Use **•••** for hold-to-record, floating controls and automatic copying. Choose the source before holding the shortcut. A regular click on **Record** always uses toggle mode.
- **No limit** saves the original directly. If a clip exceeds a target, RustReel keeps it and tries to produce a full-length `.share.mp4`. Failed exports leave the clipboard untouched. **Play**, **Copy file** and **Show file** work on the last completed result.
- Windows uses Graphics Capture, Media Foundation and the Windows transcoder. Resize or close a captured window to end that recording. Closing the idle panel keeps RustReel available in the notification area when possible. Use **Quit RustReel** to exit.
- On Linux, use the direct X11 source list or the desktop portal. A Wayland region is drawn on a snapshot of a display you have authorized. A desktop without a global shortcut or tray may require restoring the window to stop. See [runtime setup and limitations](docs/BUILD.md).

## Recording on a Mac

<p align="left"><img src="docs/capsule.png" width="205" alt="Floating recording controls showing duration, size and stop"></p>

- Grant **Screen & System Audio Recording** access when prompted. Reopen RustReel if macOS asks. Microphone permission is only requested when you enable that input.
- Pick **Display**, **Window** or **Region**. Use the source row to change your selection. Press Esc to cancel a region selection.
- Open **•••** for hold-to-record mode, the floating controls and automatic copying. Closing the window keeps the recorder in the menu bar. **⌘Q** quits.
- Choose **No limit** to skip extra encoding. With a target selected, RustReel keeps the original and creates a smaller `.share.mp4` only if needed. If the copy cannot fit, RustReel preserves the original and leaves the clipboard unchanged.
- The 30 and 60 fps settings are ceilings. Actual frame delivery depends on the source. Resolution presets cap the longer edge without upscaling.

## Where your clips go

Every clip gets a new directory inside `Recordings/` next to the executable or Mac app. A `.partial.mp4` suffix means the recording did not finish. Recovery is not guaranteed. Keep the drive connected until saving and pasting are complete.

Clipboard operations point to the local file. Other apps with clipboard access may see the reference. Review the clip before sending it, especially when recording system audio. Quality, size, cursor, shortcut mode, floating controls and auto-copy preferences are stored in `RustReel.json` beside the app. Audio opt-ins and selected sources are never saved.

## Development

The [Rust core](src/lib.rs) manages recording state, filenames, MP4 structure checks and export budgets. The [Mac app](macos/) uses SwiftUI, AppKit, ScreenCaptureKit and AVFoundation. The [Windows app](windows/) uses Rust, Win32 and windows-capture. The [Linux launcher](linux/) runs an embedded Python adapter for GTK, X11, desktop portals and GStreamer.

See the [build guide](docs/BUILD.md) and [test notes](docs/TESTING.md). For bug reports, include the OS, desktop environment, capture source, steps and expected result. Please use synthetic examples and remove private information.

## License

[MIT](LICENSE). Third-party dependencies retain their respective licenses.
