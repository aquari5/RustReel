//! Only synthetic content. Opt in with the ignored tests on a disposable desktop.
use crate::{media, Error};
use rustreel::{inspect_movie, Preferences};
use std::path::PathBuf;
use std::time::Instant;

fn test_folder() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join(".local/desktop-tests");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn pattern(w: usize, h: usize) -> Vec<u8> {
    let mut image = vec![255u8; w * h * 4];
    let mut seed = 0x5b7a3d8cu32;
    for (i, pixel) in image.chunks_exact_mut(4).enumerate() {
        let y = i / w;
        if y < h / 6 {
            pixel[..3].copy_from_slice(&[0, 0, 255]);
        } else if y >= 5 * h / 6 {
            pixel[..3].copy_from_slice(&[255, 0, 0]);
        } else {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            pixel[..3].copy_from_slice(&seed.to_le_bytes()[1..]);
        }
    }
    image
}

fn tone(n: usize, hz: f64) -> i16 {
    ((n as f64 * std::f64::consts::TAU * hz / 48000.).sin() * 9000.) as i16
}

#[test]
#[ignore = "Requires Windows H.264 and AAC components"]
fn native_media() -> Result<(), Error> {
    let _runtime = media::Runtime::start()?;
    let dir = test_folder();
    for (w, h, fps, seconds, audio) in [(640, 360, 30, 2, false), (1920, 1080, 60, 5, true)] {
        let path = dir.join(format!("native-{h}.mp4"));
        let _ = std::fs::remove_file(path.with_extension("share.mp4"));
        let mut pixels = pattern(w as usize, h as usize);
        let size = (w, h);
        let t = Instant::now();
        let writer = media::Writer::new(&path, size, fps, audio)?;
        let setup = t.elapsed();
        let n = fps * seconds;
        for i in 0..n {
            let at = |k: u32| k as i64 * 10_000_000 / fps as i64;
            // Shift the center texture. The colored bands serve as orientation markers.
            let stride = w as usize * 4;
            pixels[h as usize / 6 * stride..(5 * h as usize / 6) * stride]
                .rotate_left(4 * ((i * 17 + 131) % w) as usize);
            writer.frame(&pixels, at(i), at(i + 1) - at(i))?;
            if audio {
                let first = i * 48000 / fps;
                let pcm: Vec<i16> = (first..first + 48000 / fps)
                    .flat_map(|k| [tone(k as usize, 440.), tone(k as usize, 880.)])
                    .collect();
                writer.pcm(&pcm, first as u64)?;
            }
        }
        let stop = Instant::now();
        writer.finish()?;
        let elapsed = t.elapsed();
        let info = inspect_movie(&path)?;
        println!("MEDIA size={w}x{h} fps={fps} audio={audio} frames={n} setup_ms={} elapsed_ms={} finish_ms={} bytes={} duration_ms={}",setup.as_millis(),elapsed.as_millis(),stop.elapsed().as_millis(),path.metadata()?.len(),info.millis);
        assert!(info.millis.abs_diff(seconds as u64 * 1000) < 150);
        assert_eq!(info.audio, audio);
        let original = path.metadata()?.len();
        let prefs = Preferences {
            max_mb: 5,
            fps,
            ..Default::default()
        };
        let t = Instant::now();
        let result = media::share(&path, size, prefs, audio)?;
        assert_eq!(path.metadata()?.len(), original);
        assert!(result.metadata()?.len() <= 5_000_000);
        if audio {
            assert_ne!(path, result, "Test input must exercise the encoder");
            println!(
                "SHARE elapsed_ms={} bytes={} duration_ms={}",
                t.elapsed().as_millis(),
                result.metadata()?.len(),
                inspect_movie(&result)?.millis
            );
        } else {
            assert_eq!(path, result)
        }
    }
    Ok(())
}

// This test draws an opaque moving fixture on the ephemeral runner. A region
// lies entirely inside the fixture. The test never opens an audio endpoint.
#[test]
#[ignore = "Requires a disposable interactive Windows desktop"]
fn live_window_and_region() -> Result<(), Error> {
    use crate::{
        audio::Inputs,
        capture::{self, Job, Notice, Region, Source},
    };
    use std::{
        ptr::null_mut,
        sync::{
            atomic::{AtomicBool, Ordering},
            mpsc, Arc,
        },
        thread,
        time::Duration,
    };
    use windows_capture::{monitor::Monitor, window::Window};
    use windows_sys::Win32::{
        Foundation::*, Graphics::Gdi::*, System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    };
    if std::env::var("GITHUB_ACTIONS").as_deref() != Ok("true") {
        return Err("Run this integration test in the disposable GitHub runner.".into());
    }
    unsafe {
        let instance = GetModuleHandleW(null_mut());
        let title = crate::wide("RustReel capture test");
        let class = WNDCLASSW {
            lpfnWndProc: Some(DefWindowProcW),
            hInstance: instance,
            lpszClassName: title.as_ptr(),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST,
            title.as_ptr(),
            title.as_ptr(),
            WS_POPUP | WS_VISIBLE,
            20,
            20,
            640,
            360,
            null_mut(),
            null_mut(),
            instance,
            null_mut(),
        );
        if hwnd.is_null() {
            return Err(std::io::Error::last_os_error().into());
        }
        let render = |n: i32| {
            let dc = GetDC(hwnd);
            let fill = |a, b, c, d, color| {
                let brush = CreateSolidBrush(color);
                FillRect(
                    dc,
                    &RECT {
                        left: a,
                        top: b,
                        right: c,
                        bottom: d,
                    },
                    brush,
                );
                DeleteObject(brush);
            };
            fill(0, 0, 640, 60, 0x0000ff);
            fill(0, 60, 640, 300, 0x453123);
            fill(n % 520, 60, n % 520 + 120, 300, 0x27e581);
            fill(0, 300, 640, 360, 0xff0000);
            ReleaseDC(hwnd, dc);
            GdiFlush();
        };
        let window = Window::from_raw_hwnd(hwnd);
        let display = Monitor::primary()?;
        let crop = Region {
            x: 52,
            y: 38,
            width: 576,
            height: 324,
        };
        for iteration in 1..=3 {
            for (case, source, fps, expected) in [
                ("window", Source::Window(window), 30, (640, 360)),
                (
                    "region",
                    Source::Display(display, Some(crop)),
                    60,
                    (576, 324),
                ),
            ] {
                render(0);
                let (tx, rx) = mpsc::channel();
                let stop = Arc::new(AtomicBool::new(false));
                let started = Instant::now();
                let job = Job {
                    root: test_folder().join(case),
                    source,
                    prefs: Preferences {
                        cursor: false,
                        fps,
                        ..Default::default()
                    },
                    inputs: Inputs::default(),
                    stop: stop.clone(),
                    notices: tx,
                };
                let worker = thread::spawn(move || capture::record(job));
                let mut ready = None;
                let (mut cpu, mut peak, mut usage) = (0.0, 0usize, 0.0);
                let mut end = None;
                let mut msg = MSG::default();
                while !worker.is_finished() {
                    while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                    if let Ok(Notice::Ready(_)) = rx.try_recv() {
                        cpu = resources().0;
                        ready = Some(Instant::now())
                    }
                    if ready.is_some() && end.is_none() {
                        let (now, rss) = resources();
                        peak = peak.max(rss);
                        usage = now - cpu;
                    }
                    if ready.is_some_and(|t| t.elapsed() >= Duration::from_secs(4)) && end.is_none()
                    {
                        stop.store(true, Ordering::Release);
                        end = Some(Instant::now());
                    }
                    if started.elapsed() > Duration::from_secs(30) {
                        stop.store(true, Ordering::Release);
                        return Err("Timed out waiting for screen capture".into());
                    }
                    render((started.elapsed().as_millis() / 2) as i32);
                    thread::sleep(Duration::from_millis(8));
                }
                let clip = worker.join().unwrap()?;
                let saved = Instant::now();
                assert!(clip.warning.is_none(), "{:?}", clip.warning);
                let info = inspect_movie(&clip.file)?;
                let setup = ready
                    .ok_or("Recording did not start")?
                    .duration_since(started);
                let finish = saved.duration_since(end.ok_or("Recording ended too early")?);
                println!("CAPTURE case={case} size={:?} fps={fps} frames={} skipped={} start_ms={} capture_ms={} save_ms={} bytes={} duration_ms={}",
                clip.size,clip.frames,clip.skipped,setup.as_millis(),clip.elapsed.as_millis(),
                finish.as_millis(),clip.file.metadata()?.len(),info.millis);
                println!(
                    "SOURCE case={case} received={} limited={} skipped={}",
                    clip.received, clip.limited, clip.skipped
                );
                println!("WINDOWS case={case} iteration={iteration} width={} height={} frames={} duration_ms={} target_fps={fps} received={} limited={} skipped={} start_ms={} save_ms={} bytes={} cpu_one_core_pct={:.1} peak_rss_mib={:.1}",
                clip.size.0,clip.size.1,clip.frames,info.millis,clip.received,clip.limited,clip.skipped,setup.as_millis(),finish.as_millis(),clip.file.metadata()?.len(),100.*usage/clip.elapsed.as_secs_f64(),peak as f64/1048576.);
                assert_eq!(clip.size, expected);
                assert!(!info.audio);
                assert!(info.millis.abs_diff(4000) < 250);
                assert!(clip.frames > 5 && clip.frames <= 4 * fps as u64 + 4);
                std::fs::copy(&clip.file, test_folder().join(format!("{case}.mp4")))?;
            }
        }
        DestroyWindow(hwnd);
        UnregisterClassW(title.as_ptr(), instance);
    }
    Ok(())
}

// Exclude the fixture drawing thread from process CPU. Working set includes
// the entire test process. Both values are sampled while recording is active.
fn resources() -> (f64, usize) {
    use windows_sys::Win32::{
        Foundation::FILETIME,
        System::{
            ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
            Threading::*,
        },
    };
    unsafe {
        let process = GetCurrentProcess();
        let ticks = |t: FILETIME| ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64;
        let mut a = FILETIME::default();
        let mut b = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        assert_ne!(
            GetProcessTimes(process, &mut a, &mut b, &mut kernel, &mut user),
            0
        );
        let all = ticks(kernel) + ticks(user);
        assert_ne!(
            GetThreadTimes(GetCurrentThread(), &mut a, &mut b, &mut kernel, &mut user),
            0
        );
        let fixture = ticks(kernel) + ticks(user);
        let mut stats = PROCESS_MEMORY_COUNTERS::default();
        let bytes = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        assert_ne!(K32GetProcessMemoryInfo(process, &mut stats, bytes), 0);
        (
            all.saturating_sub(fixture) as f64 / 10_000_000.,
            stats.WorkingSetSize,
        )
    }
}
