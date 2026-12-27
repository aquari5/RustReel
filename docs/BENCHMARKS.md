# Desktop recording benchmarks

These measurements predate the compact toolbar. The [toolbar checks](https://github.com/aquari5/RustReel/actions/runs/52025508419) cover the newer interface.

The [x64 workflow](https://github.com/aquari5/RustReel/actions/runs/52019387641) tested commit [00f6d06](https://github.com/aquari5/RustReel/commit/00f6d065e02c7e94cbe28557738c60af1418f813) on 26 December 2026. A separate ARM64 VM ran both X11 and Wayland with the same application code. The [42 capture measurements](benchmarks.csv) include the 30 repeated benchmark trials and the shorter functional checks. [Testing instructions](TESTING.md) explain how to reproduce the runs.

**What the measurements show.** The Ubuntu X11 runner wrote 1080p60 with system and microphone audio in three trials. At 60 fps, the Windows virtual desktop delivered only 91–96 capture callbacks in about four seconds. The MP4s averaged 22.4–23.9 fps. A separate Windows test fed 300 generated 1080p60 frames to the encoder and decoded the resulting five-second MP4. Actual capture at 60 fps on a Windows PC remains unverified.

## Recording results

Each cell is the median of three trials. Start and save times are milliseconds. File sizes are decimal kB. Working set or resident memory is in MiB. CPU is expressed as a percentage of one logical CPU, so 122% means roughly 1.22 cores. Each source and system had a different workload.

| Platform and source | Pixels | Cap | File fps | Start | Save | CPU | Peak MiB | kB |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Windows x64 · window | 640 × 360 | 30 | 22.0 | 116.0 | 17.0 | 7.8% | 68.5 | 67.4 |
| Windows x64 · region | 576 × 324 | 60 | 23.4 | 85.0 | 25.0 | 8.9% | 67.0 | 101.8 |
| X11 x64 · display | 1280 × 720 | 30 | 30.0 | 117.6 | 44.2 | 53.1% | 329.6 | 156.7 |
| X11 x64 · display | 1920 × 1080 | 30 | 30.0 | 117.2 | 37.6 | 68.5% | 373.1 | 191.4 |
| X11 x64 · display | 1920 × 1080 | 60 | 60.0 | 117.4 | 43.6 | 122.1% | 361.8 | 287.1 |
| X11 ARM64 · display | 1280 × 720 | 30 | 30.0 | 83.0 | 37.4 | 33.7% | 329.4 | 156.9 |
| X11 ARM64 · display | 1920 × 1080 | 30 | 30.0 | 83.3 | 38.3 | 41.0% | 359.5 | 190.6 |
| X11 ARM64 · display | 1920 × 1080 | 60 | 60.0 | 84.3 | 22.6 | 48.0% | 356.0 | 287.7 |
| Wayland ARM64 · display | 1280 × 720 | 30 | 30.0 | 8.1 | 34.1 | 17.1% | 168.1 | 268.3 |
| Wayland ARM64 · region | 640 × 360 | 60 | 60.0 | 7.8 | 19.6 | 13.2% | 150.4 | 120.3 |

- **Windows x64** used a 1024 × 768 Microsoft Hyper-V desktop on Windows Server 2025. A moving test window has red and blue orientation markers and a moving green bar. A second test crops an interior region of the display. Each trial lasted four seconds with audio off. CPU includes the recording process during capture with the test animation thread subtracted. Memory samples include the whole test process. The first window start took 461 ms. Later starts were 116 and 108 ms. The frame handoff reported zero queue overwrites. Windows uses variable frame timing and can intentionally limit closely spaced callbacks.
- **X11** used a 1920 × 1080 Xvfb screen, Openbox and a moving 800 × 450 video test pattern. The x64 host ran Ubuntu 24.04 with GStreamer 1.24.2. The ARM64 guest ran Debian 13 with GStreamer 1.26.2. Trials lasted five seconds with both audio inputs. In the nine x64 performance trials, GStreamer's rate converter reported no dropped or repeated frames. That counter covers the converter only.
- **Wayland** used an isolated 1280 × 720 Sway 1.12 session with the wlroots portal 0.9.0, PipeWire 1.6.12 and GStreamer 1.28.10. The Debian ARM64 guest had four virtual CPUs and 4 GiB of RAM. The display trials used both audio sources, the region trials used the output monitor. Each lasted three seconds. The encoder reads the latest portal frame at the chosen cadence. A 60 fps file can include repeated images when the source changes more slowly. Motion was checked on decoded frames.
- **Linux measurements** cover GTK, capture and encoding CPU time inside the adapter. Resident memory adds samples of the Rust test parent and the adapter every 50 ms, including shared pages. The fixture, sound generators, decoding checks, compositor and audio server are separate processes. Repeated recordings share one application process. In particular, the X11 runs retained substantial memory between clips.
- **Timing** starts with a record command and ends at the recorder's active state. For a preselected region or portal stream this excludes user selection and authorization. Save time ends when the file is ready. Benchmark trials had no size cap. These short virtual-machine tests provide no comparison with OBS or other recorders.

## Sound, file integrity and size limits

| Test | Source | Target | Result | Export timing |
|---|---:|---:|---:|---:|
| Windows · 1080p60 test pattern, stereo tones | 14,840,923 B | 5 MB | 3,661,437 B | 3.16 s |
| X11 x64 · 1080p30 moving noise, two audio inputs | 7,411,124 B | 5 MB | 4,664,890 B | 4.31 s including stop and copy |
| X11 ARM64 · same export fixture | 7,410,982 B | 5 MB | 4,679,236 B | 1.50 s including stop and copy |

The first Windows export exceeded 5 MB. The second pass reduced the pixel rate, preserved the 5.013-second duration and kept both test tones. The Windows encoder-only 1080p60 run took 1.71 s for 300 generated frames, including frame preparation and finalization. The separate Windows UI test selected 640 × 360 by dragging and verified the resulting file clipboard and saved options.

The Linux harness supplied distinct 440 and 880 Hz tones on the virtual output and microphone, checked their presence or absence in decoded PCM, and checked a video-only result. The largest measured gap between audio and video track start timestamps was 57.3 ms. Acoustic latency was outside the test. Physical Windows audio endpoints were unavailable. The Windows suite checked stereo PCM, AAC, timeline mixing, silence gaps and file playback by decoding, without observing a physical microphone or WASAPI loopback session.

## Interpreting the raw rows

`bench` identifies repeated trials. Empty cells mean the measurement did not apply. Windows reports `received` callbacks, `limited` callbacks filtered for the selected rate and `skipped` replacements of a pending frame. A callback at shutdown can fall outside the saved interval. Linux reports GStreamer `dropped` and `duplicated` counts. `skew_ms` is the absolute difference between stream start times. File sizes are in bytes. The share rows report the original file and `share_bytes` independently.

Capture limits, codecs, cold starts, available memory, graphics drivers, display refresh rate and desktop sharing permissions can all change the result. Test an actual target machine before making performance claims.
