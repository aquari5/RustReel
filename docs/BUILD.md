# Build RustReel

Start in the repository root with a current stable Rust toolchain and Cargo. The three manifests have separate lockfiles. The root package is a library. Use the platform scripts below to build a desktop application.

## macOS

Use an Apple silicon Mac with macOS 15 or later and Xcode or Command Line Tools with a macOS 15+ SDK. The build uses Swift in Swift 5 language mode.

```sh
bash scripts/mac.sh
open dist/macOS/RustReel.app
```

The build links the Rust static library into the Swift application, generates an icon set from the checked-in artwork, applies an ad hoc signature and verifies it. The alpha has no Developer ID signature or Apple notarization. If your Mac blocks downloaded software, review the source and build locally.

Run `RR_RENDER=1 bash scripts/mac.sh` in a graphical session to regenerate the README artwork and example views. This renders the interface with example values and does not capture your desktop.

## Windows

Use a Windows x64 machine with the MSVC Rust toolchain, Visual Studio C++ Build Tools, a Windows SDK and Python 3.11+ available as `python`. The first build fetches the locked crates. Run in PowerShell.

```powershell
./scripts/windows.ps1
./dist/Windows/RustReel.exe
```

The build creates a license inventory from verified crate archives. Keep `THIRD-PARTY.txt` with the executable when redistributing it. The executable is unsigned. The MSVC build needs the x64 Visual C++ runtime (VCRUNTIME140.dll). Use Windows 11 x64 with Direct3D 11, Windows Graphics Capture, H.264 and AAC support. On Windows N editions install the Media Feature Pack. A Windows Media Foundation encoder and a WinRT transcoder must be available. The app does not require FFmpeg.

Click the source name to list displays or visible application windows. For **Region**, click **Select area…** and choose a display if prompted. Drag in either direction, or press Escape to cancel. Selections stay on one monitor. Hold mode uses the registered Ctrl + Shift + R shortcut. If another application owns that shortcut, use the buttons. The floating panel appears only if Windows accepts its capture exclusion. Windows controls microphone access in Settings. The system audio switch records the default playback endpoint.

## Linux

The executable contains a GTK 3 adapter executed by `python3 -I -B`. Use a Python installation with the system PyGObject, Cairo and GStreamer bindings on its search path. These Ubuntu packages cover capture, H.264, AAC, share export and file copying.

```sh
sudo apt install python3-gi python3-gi-cairo python3-gst-1.0 gir1.2-gtk-3.0 gir1.2-gstreamer-1.0 \
  gstreamer1.0-plugins-base gstreamer1.0-plugins-good gstreamer1.0-plugins-bad \
  gstreamer1.0-plugins-ugly gstreamer1.0-libav gstreamer1.0-pipewire gstreamer1.0-x \
  pipewire xdg-desktop-portal pulseaudio-utils x11-utils xclip wl-clipboard
```

- **Wayland** needs a ScreenCast portal backend for the active desktop, such as `xdg-desktop-portal-gnome`, `xdg-desktop-portal-kde` or `xdg-desktop-portal-wlr`. A portal controls which sources and cursor options are available. If a request is denied, RustReel ends that attempt. On a headless Sway test desktop, Sway 1.12 with xdg-desktop-portal-wlr 0.9.0 completed the tests. The older Pixman combination failed to negotiate a source. See the [upstream issue](https://github.com/emersion/xdg-desktop-portal-wlr/issues/289).
- **Wayland shortcuts** use the GlobalShortcuts portal when available. Choose **Options → Set global shortcut…** to bind a shortcut. Otherwise use the focused controls. Complete the portal picker before holding the shortcut. The ready state keeps the user-approved stream open until you cancel with Escape or finish recording. Video is written only while recording.
- **X11** uses `ximagesrc` and the window manager's client list. Keep the chosen window visible, unobstructed and at its original size. The window manager must support the client list for window selection. For a portal instead, enable **Use system picker**. The X11 tray icon depends on a compatible panel.
- **Audio** uses a running PulseAudio or PipeWire Pulse server. Confirm `pactl get-default-sink` and `pactl get-default-source` report the desired devices. The output monitor must appear in `pactl list short sources`. A monitor cannot be used as the microphone. Both controls default to off.
- **Controls** are minimized for capture. The floating timer is shown for an isolated Wayland window or where it fits outside the X11 source. Full display recording on one screen uses the taskbar, the registered shortcut or the restored window. A compositor can restrict placement and minimization. Keep controls outside the frame.
- **Clipboard** uses `wl-copy` on Wayland or `xclip` on X11. Destinations must accept a file URI list. **Show file** opens the containing folder if the file manager cannot select a file.

```sh
bash scripts/linux.sh
./dist/Linux/rustreel
```

The Linux encoder uses x264 in software. Launching from a terminal displays any missing dependency errors. Check that the volume permits execution. See [testing](TESTING.md) to reproduce the measurements.

## CI packages

[Build](../.github/workflows/build.yml) builds macOS, Windows and Linux on main, version tags, pull requests and manual dispatch. The separate [Desktop checks](../.github/workflows/desktop.yml) workflow exercises the preview on disposable Windows and Ubuntu runners. It retains the test builds, dependency notices and renders of the toolbar for one day. It never uploads synthetic recordings or publishes a release.
