#![windows_subsystem = "windows"]
//! Native Windows recorder, notification icon, shortcut and file clipboard.
mod audio;
mod capture;
mod media;
mod menu;
#[cfg(test)]
mod native_tests;
mod paint;
mod panel;
mod picker;
mod scale;
use audio::Inputs;
use capture::{Job, Notice, Region, Source};
use rustreel::Preferences;
use std::{
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    process::Command,
    ptr::null_mut,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    thread,
    time::Instant,
};
use windows_capture::{monitor::Monitor, window::Window};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{DataExchange::*, LibraryLoader::GetModuleHandleW, Memory::*},
    UI::{
        Controls::{DRAWITEMSTRUCT, ODS_FOCUS, ODS_SELECTED},
        HiDpi::*,
        Input::KeyboardAndMouse::*,
        Shell::*,
        WindowsAndMessaging::*,
    },
};
type Error = Box<dyn std::error::Error + Send + Sync>;
const ACTION: u32 = WM_APP + 1;
const CLOSE: u32 = WM_APP + 2;
const TRAY: u32 = WM_APP + 3;
const RECORD: usize = 1;
const FOLDER: usize = 2;
const MENU: usize = 3;
const DISPLAY: usize = 4;
const WINDOW: usize = 5;
const REGION: usize = 6;
const SOURCE: usize = 7;
const DISMISS: usize = 8;
const SYSTEM: usize = 9;
const MIC: usize = 10;
const CURSOR: usize = 11;
const PLAY: usize = 15;
const COPY: usize = 16;
const REVEAL: usize = 17;
const HOLD: usize = 18;
const AUTO: usize = 19;
const FLOAT: usize = 20;
const QUIT: usize = 21;
const STATUS: usize = 22;
const HIDE: usize = 23;
const BAR: usize = 24;
const LIMITS: [u32; 5] = [0, 5, 10, 25, 50];
const WIDTHS: [u32; 4] = [1280, 1920, 2560, 3840];

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
unsafe fn copy_file(hwnd: HWND, p: &Path) -> bool {
    let words: Vec<u16> = p.as_os_str().encode_wide().chain([0, 0]).collect();
    // DROPFILES with fWide=TRUE followed by a double-NUL-terminated UTF-16 list.
    let block = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, 20 + words.len() * 2);
    if block.is_null() {
        return false;
    }
    let bytes = GlobalLock(block) as *mut u8;
    if bytes.is_null() {
        GlobalFree(block);
        return false;
    }
    bytes.cast::<u32>().write(20);
    bytes.add(16).cast::<u32>().write(1);
    std::ptr::copy_nonoverlapping(words.as_ptr(), bytes.add(20).cast(), words.len());
    GlobalUnlock(block);
    if OpenClipboard(hwnd) == 0 {
        GlobalFree(block);
        return false;
    }
    let ok = EmptyClipboard() != 0 && !SetClipboardData(15, block).is_null();
    CloseClipboard();
    if !ok {
        GlobalFree(block);
    }
    ok
}

unsafe fn set(hwnd: HWND, text: &str) {
    SetWindowTextW(hwnd, wide(text).as_ptr());
}
unsafe fn enabled(hwnd: HWND, id: usize, yes: bool) {
    EnableWindow(GetDlgItem(hwnd, id as i32), yes as i32);
}
unsafe fn text(hwnd: HWND, id: usize, s: &str) {
    let child = GetDlgItem(hwnd, id as i32);
    if child.is_null() {
        return;
    }
    let had_text = GetWindowTextLengthW(child) > 0;
    set(child, s);
    InvalidateRect(child, null_mut(), 0);
    if id == STATUS && !panel::is_bar(hwnd) && had_text == s.is_empty() {
        panel::layout(hwnd, false, None);
    }
}
unsafe fn mark(hwnd: HWND, id: usize, selected: bool) {
    let h = GetDlgItem(hwnd, id as i32);
    let value = GetWindowLongPtrW(h, GWLP_USERDATA);
    SetWindowLongPtrW(h, GWLP_USERDATA, (value & !1) | selected as isize);
    InvalidateRect(h, null_mut(), 0);
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_COMMAND => {
            if wp >> 16 == 0 {
                PostMessageW(hwnd, ACTION, wp & 0xffff, 0);
            }
            0
        }
        WM_CLOSE => {
            PostMessageW(hwnd, CLOSE, 0, 0);
            0
        }
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut paint);
            paint::surface(hwnd, dc);
            EndPaint(hwnd, &paint);
            0
        }
        WM_ERASEBKGND => 1,
        WM_DRAWITEM => {
            if lp != 0 {
                paint::draw(&*(lp as *const DRAWITEMSTRUCT));
            }
            1
        }
        WM_SETTINGCHANGE | WM_THEMECHANGED => {
            paint::theme();
            RedrawWindow(
                hwnd,
                null_mut(),
                null_mut(),
                RDW_ALLCHILDREN | RDW_INVALIDATE,
            );
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_DPICHANGED if lp != 0 => {
            panel::layout(hwnd, true, Some(*(lp as *const RECT)));
            0
        }
        WM_NCHITTEST => panel::hit(hwnd, wp, lp),
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

unsafe fn tray_icon(hwnd: HWND, icon: HICON, action: u32, tooltip: &str) -> bool {
    let mut data = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_ICON | NIF_TIP | NIF_MESSAGE,
        uCallbackMessage: TRAY,
        hIcon: icon,
        ..Default::default()
    };
    for (a, b) in data.szTip.iter_mut().take(126).zip(tooltip.encode_utf16()) {
        *a = b
    }
    Shell_NotifyIconW(action, &data) != 0
}

unsafe fn show_options(h: HWND, sound: Inputs) {
    for (id, name, on) in [
        (SYSTEM, "System audio", sound.system),
        (MIC, "Microphone", sound.mic),
    ] {
        mark(h, id, on);
        text(
            h,
            id,
            &format!("{} {}", name, if on { "On" } else { "Off" }),
        );
    }
}
unsafe fn app_icon() -> HICON {
    // One-bit mask and BGRA pixels for a native notification icon.
    let mut pixels = [0u32; 32 * 32];
    let mut mask = [0xffu8; 32 * 4];
    for y in 0i32..32 {
        for x in 0i32..32 {
            let inside =
                (x - 15).pow(2) + (y - 15).pow(2) <= 14 * 14 || (y >= 26 && y < 30 && x >= 15);
            let hole = [(15, 6), (24, 13), (20, 22), (10, 22), (6, 13), (15, 15)]
                .iter()
                .any(|&(a, b)| {
                    (x - a).pow(2) + (y - b).pow(2) <= if a == 15 && b == 15 { 3 } else { 12 }
                });
            if inside {
                let i = (y * 32 + x) as usize;
                pixels[i] = if hole { 0xff19191b } else { 0xffff6a30 };
                mask[i / 8] &= !(128u8 >> (i % 8));
            }
        }
    }
    CreateIcon(
        GetModuleHandleW(null_mut()),
        32,
        32,
        1,
        32,
        mask.as_ptr(),
        pixels.as_ptr().cast(),
    )
}
unsafe fn show_file(path: &Path) {
    let target: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    ShellExecuteW(
        null_mut(),
        wide("open").as_ptr(),
        target.as_ptr(),
        null_mut(),
        null_mut(),
        SW_SHOWNORMAL,
    );
}
fn main() {
    unsafe { run() }
}
unsafe fn run() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let folder = exe.parent().unwrap();
    let root = folder.join("Recordings");
    let mut prefs = Preferences::load(folder);
    let mut sound = Inputs::default();
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    let instance = GetModuleHandleW(null_mut());
    let name = wide("RustReel");
    let icon = app_icon();
    let Some(_graphics) = paint::Graphics::start() else {
        return;
    };
    paint::theme();
    let class = WNDCLASSW {
        lpfnWndProc: Some(proc),
        hInstance: instance,
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        style: CS_DROPSHADOW,
        hIcon: icon,
        lpszClassName: name.as_ptr(),
        ..Default::default()
    };
    if RegisterClassW(&class) == 0 {
        return;
    }
    let dpi = GetDpiForSystem().max(96) as i32;
    let px = |value: i32| (value * dpi + 48) / 96;
    let mut work = RECT {
        left: 0,
        top: 0,
        right: GetSystemMetrics(SM_CXSCREEN),
        bottom: GetSystemMetrics(SM_CYSCREEN),
    };
    SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut work as *mut RECT).cast(), 0);
    let center = |width| (work.left + (work.right - work.left - px(width)) / 2).max(work.left);
    let (w, h) = panel::SIZE;
    let hwnd = CreateWindowExW(
        WS_EX_APPWINDOW | WS_EX_TOPMOST,
        name.as_ptr(),
        name.as_ptr(),
        WS_POPUP | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN,
        center(w),
        (work.bottom - px(h + 36)).max(work.top),
        px(w),
        px(h),
        null_mut(),
        null_mut(),
        instance,
        null_mut(),
    );
    if hwnd.is_null() {
        return;
    }
    let (w, h) = panel::TIMER;
    let bar = CreateWindowExW(
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        name.as_ptr(),
        wide("RustReel · Stop").as_ptr(),
        WS_POPUP | WS_CLIPCHILDREN,
        center(w),
        work.top + px(28),
        px(w),
        px(h),
        null_mut(),
        null_mut(),
        instance,
        null_mut(),
    );
    SetWindowLongPtrW(bar, GWLP_USERDATA, BAR as isize);
    let can_float = !bar.is_null() && SetWindowDisplayAffinity(bar, WDA_EXCLUDEFROMCAPTURE) != 0;
    SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
    let registered = RegisterHotKey(hwnd, 1, MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT, 82) != 0;
    let _tips = panel::build(hwnd, bar, registered);
    let tray = tray_icon(hwnd, icon, NIM_ADD, "RustReel");
    let mut picker = menu::Picker::new(hwnd);
    show_options(hwnd, sound);
    if !registered {
        text(hwnd, STATUS, "Shortcut in use. Use Record to start.");
    }
    ShowWindow(hwnd, SW_SHOW);
    let (tx, rx) = mpsc::channel();
    let mut stop = Arc::new(AtomicBool::new(false));
    let (mut busy, mut closing, mut holding) = (false, false, false);
    let mut last: Option<PathBuf> = None;
    let mut last_detail = String::new();
    let mut recording: Option<(Instant, PathBuf, Option<u64>)> = None;
    let mut msg = MSG::default();
    while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
        let mut action = match msg.message {
            WM_HOTKEY => RECORD,
            WM_KEYDOWN if msg.wParam == VK_ESCAPE as usize => HIDE,
            ACTION => msg.wParam,
            CLOSE if msg.hwnd == bar => RECORD,
            CLOSE if tray && !busy => {
                ShowWindow(hwnd, SW_HIDE);
                0
            }
            CLOSE => QUIT,
            TRAY if msg.lParam == WM_LBUTTONUP as isize => {
                ShowWindow(hwnd, SW_RESTORE);
                SetForegroundWindow(hwnd);
                0
            }
            TRAY if msg.lParam == WM_RBUTTONUP as isize => menu::options(hwnd, prefs, true, busy),
            _ => 0,
        };
        if action == MENU && !busy {
            action = menu::options(hwnd, prefs, false, false);
        }
        if action == HIDE {
            PostMessageW(hwnd, CLOSE, 0, 0);
            continue;
        }
        if action == QUIT {
            if !busy {
                break;
            }
            closing = true;
            action = RECORD;
        }
        if action == FOLDER && std::fs::create_dir_all(&root).is_ok() {
            show_file(&root);
        }
        if !busy {
            let mut select_area = false;
            match action {
                DISPLAY | WINDOW | REGION => {
                    if picker.mode == action {
                        select_area = picker.choose(hwnd);
                    } else {
                        picker.change(hwnd, action);
                    }
                }
                SOURCE => select_area = picker.choose(hwnd),
                DISMISS => text(hwnd, STATUS, ""),
                SYSTEM => sound.system = !sound.system,
                MIC => sound.mic = !sound.mic,
                CURSOR => prefs.cursor = !prefs.cursor,
                n if (menu::LIMIT..menu::LIMIT + LIMITS.len()).contains(&n) => {
                    prefs.max_mb = LIMITS[n - menu::LIMIT]
                }
                n if (menu::WIDTH..menu::WIDTH + WIDTHS.len()).contains(&n) => {
                    prefs.width = WIDTHS[n - menu::WIDTH]
                }
                n if (menu::RATE..menu::RATE + 2).contains(&n) => {
                    prefs.fps = if n == menu::RATE { 30 } else { 60 }
                }
                HOLD => prefs.hold = !prefs.hold,
                FLOAT => prefs.capsule = !prefs.capsule,
                AUTO => prefs.auto_copy = !prefs.auto_copy,
                PLAY | REVEAL | COPY => {
                    if let Some(path) = last.as_ref().filter(|p| p.is_file()) {
                        if action == PLAY {
                            show_file(path);
                        } else if action == REVEAL {
                            let _ = Command::new("explorer.exe")
                                .arg("/select,")
                                .arg(path)
                                .spawn();
                        } else {
                            if copy_file(hwnd, path) {
                                text(hwnd, STATUS, &format!("File copied.\n{last_detail}"));
                            } else {
                                text(hwnd, STATUS, "Clipboard unavailable. Try again.");
                            }
                        }
                    } else {
                        text(hwnd, STATUS, "File unavailable. Open Recordings.")
                    }
                }
                _ => (),
            }
            if matches!(action, SYSTEM | MIC) {
                show_options(hwnd, sound)
            }
            if action >= menu::WIDTH || matches!(action, CURSOR | HOLD | AUTO | FLOAT) {
                if prefs.save(folder).is_err() {
                    text(hwnd, STATUS, "Cannot save settings beside RustReel.")
                }
            }
            if action == RECORD || select_area {
                let Some(mut source) = picker.source() else {
                    text(hwnd, STATUS, "Choose a source first.");
                    continue;
                };
                if let Source::Display(display, _) = source {
                    if picker.mode == REGION {
                        if select_area || picker.region.is_none() {
                            ShowWindow(hwnd, SW_HIDE);
                            picker.region = picker::pick(display);
                            picker.update(hwnd);
                            ShowWindow(hwnd, SW_RESTORE);
                            SetForegroundWindow(hwnd);
                            if picker.region.is_none() {
                                text(hwnd, STATUS, "Selection canceled.");
                                continue;
                            }
                            if select_area || msg.message == WM_HOTKEY {
                                continue;
                            }
                        }
                        source = Source::Display(display, picker.region);
                    }
                }
                busy = true;
                holding = msg.message == WM_HOTKEY && prefs.hold;
                stop = Arc::new(AtomicBool::new(false));
                let job = Job {
                    root: root.clone(),
                    source,
                    prefs,
                    inputs: sound,
                    stop: stop.clone(),
                    notices: tx.clone(),
                };
                for id in [
                    MENU, DISPLAY, WINDOW, REGION, SOURCE, SYSTEM, MIC, PLAY, COPY, REVEAL,
                ] {
                    enabled(hwnd, id, false)
                }
                text(hwnd, RECORD, "Cancel");
                text(hwnd, STATUS, "");
                ShowWindow(hwnd, SW_MINIMIZE);
                SetTimer(hwnd, 1, if holding { 25 } else { 75 }, None);
                let tx = tx.clone();
                thread::spawn(move || {
                    let result = capture::record(job).map_err(|e| e.to_string());
                    let _ = tx.send(Notice::Finished(result));
                });
            }
        } else if action == RECORD {
            stop.store(true, Ordering::Release);
        }
        if msg.message == WM_TIMER && busy {
            if holding
                && [82, VK_CONTROL as i32, VK_SHIFT as i32]
                    .iter()
                    .any(|key| GetAsyncKeyState(*key) >= 0)
            {
                stop.store(true, Ordering::Release);
                holding = false;
            }
            if stop.load(Ordering::Acquire) {
                text(hwnd, RECORD, "Saving…");
                ShowWindow(bar, SW_HIDE);
            }
            while let Ok(event) = rx.try_recv() {
                match event {
                    Notice::Ready(file) => {
                        recording = Some((Instant::now(), file, None));
                        text(hwnd, RECORD, "Stop");
                        if prefs.capsule && can_float && !stop.load(Ordering::Acquire) {
                            ShowWindow(bar, SW_SHOWNOACTIVATE);
                        }
                    }
                    Notice::Saving => {
                        recording = None;
                        ShowWindow(bar, SW_HIDE);
                        text(hwnd, RECORD, "Saving…");
                        text(hwnd, STATUS, "");
                        if tray {
                            tray_icon(hwnd, icon, NIM_MODIFY, "RustReel · Saving");
                        }
                    }
                    Notice::Finished(result) => {
                        KillTimer(hwnd, 1);
                        busy = false;
                        holding = false;
                        recording = None;
                        ShowWindow(bar, SW_HIDE);
                        set(hwnd, "RustReel");
                        if tray {
                            tray_icon(hwnd, icon, NIM_MODIFY, "RustReel");
                        }

                        let message = match result {
                            Ok(clip) => {
                                let size = clip.file.metadata().map_or(0, |m| m.len()) as f64 / 1e6;
                                last_detail = format!(
                                    "{} × {}   ·   {:.1} s   ·   {:.2} MB",
                                    clip.size.0,
                                    clip.size.1,
                                    clip.elapsed.as_secs_f64(),
                                    size
                                );
                                let warning = clip.warning;
                                let copied = warning.is_none()
                                    && prefs.auto_copy
                                    && copy_file(hwnd, &clip.file);
                                last = Some(clip.file);
                                let result = if copied {
                                    "Copied to clipboard"
                                } else if prefs.auto_copy {
                                    "Saved. Use Copy file to retry"
                                } else {
                                    "Recording saved"
                                };
                                debug_assert!(clip.limited <= clip.received);
                                let timing = if clip.skipped > 0 {
                                    format!(
                                        "   ·   {} frames, {} skipped",
                                        clip.frames, clip.skipped
                                    )
                                } else {
                                    String::new()
                                };
                                warning
                                    .unwrap_or_else(|| format!("{result}\n{last_detail}{timing}"))
                            }
                            Err(e) if e == "Recording canceled." => e,
                            Err(e) => {
                                if !closing {
                                    MessageBoxW(
                                        hwnd,
                                        wide(&e).as_ptr(),
                                        name.as_ptr(),
                                        MB_OK | MB_ICONWARNING,
                                    );
                                }
                                "Recording incomplete. Check Recordings.".to_owned()
                            }
                        };

                        for id in [
                            MENU, DISPLAY, WINDOW, REGION, SOURCE, SYSTEM, MIC, PLAY, COPY, REVEAL,
                        ] {
                            enabled(hwnd, id, id < PLAY || last.is_some())
                        }
                        text(hwnd, RECORD, "Record");
                        if !closing {
                            ShowWindow(hwnd, SW_RESTORE);
                            text(hwnd, STATUS, &message);
                            panel::layout(hwnd, false, None);
                        }
                    }
                }
            }
            if closing && !busy {
                break;
            }
            // Keep the fast key-release and stop checks, but query the file and
            // redraw the tray, title and timer only when the clock changes.
            if let Some((start, path, shown)) = &mut recording {
                let s = start.elapsed().as_secs();
                if *shown != Some(s) && !stop.load(Ordering::Acquire) {
                    *shown = Some(s);
                    let size = path.metadata().map_or(0, |m| m.len()) as f64 / 1e6;
                    let label = format!("●   {:02}:{:02}    {:.1} MB", s / 60, s % 60, size);
                    text(bar, STATUS, label.trim_start_matches('●').trim());
                    set(hwnd, &label);
                    if tray {
                        tray_icon(hwnd, icon, NIM_MODIFY, &format!("RustReel  {label}"));
                    }
                }
            }
        }
        if IsDialogMessageW(hwnd, &msg) == 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    if tray {
        tray_icon(hwnd, icon, NIM_DELETE, "");
    }
    if registered {
        UnregisterHotKey(hwnd, 1);
    }
    panel::release_fonts(bar);
    panel::release_fonts(hwnd);
    DestroyWindow(bar);
    DestroyWindow(hwnd);
    UnregisterClassW(name.as_ptr(), instance);
    DestroyIcon(icon);
}
