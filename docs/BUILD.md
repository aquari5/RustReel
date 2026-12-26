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

The build creates a license inventory from verified crate archives. Keep `THIRD-PARTY.txt` with the executable when redistributing it. Windows 11 is the preferred test environment. The alpha is unsigned. The picker requires Windows Graphics Capture, Direct3D 11 and an available H.264 encoder.

## Linux

The executable starts a Python 3 process with the GTK adapter embedded in the binary. Install PyGObject, GTK 3, GStreamer with PipeWire, x264, h264parse and mp4mux, plus a working ScreenCast portal for your desktop. For example, on Ubuntu with GNOME, the relevant packages are listed below.

```sh
sudo apt install python3-gi python3-gst-1.0 gir1.2-gtk-3.0 gir1.2-gstreamer-1.0 \
  pipewire xdg-desktop-portal xdg-desktop-portal-gnome gstreamer1.0-pipewire \
  gstreamer1.0-plugins-base gstreamer1.0-plugins-good gstreamer1.0-plugins-bad \
  gstreamer1.0-plugins-ugly wl-clipboard
```

On KDE, use the KDE portal backend. For X11 clipboard support, use `xclip`. Clipboard helpers are optional. The portal must offer screen capture in the current session. There is no direct X11 fallback.

```sh
bash scripts/linux.sh
./dist/Linux/rustreel
```

The recorder uses software H.264 encoding. After choosing a source the window minimizes. Restore it to stop recording. If launching from a file manager fails, run the executable in a terminal to see missing dependencies. Check that the volume allows execution.

## CI packages

[Build](../.github/workflows/build.yml) runs on pushes to main, version tags, pull requests and manual dispatch. The jobs build on native hosted runners with read-only repository access. Unpack the Actions artifact and the archive inside it. Linux archives preserve executable permissions. CI does not start a screen recording or simulate user consent.
