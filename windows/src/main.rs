#![windows_subsystem = "windows"]
//! Native Windows recorder, notification icon, shortcut and file clipboard.
mod audio;
mod capture;
mod media;
#[cfg(test)]
mod native_tests;
mod picker;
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
const PICK: usize = 8;
const SYSTEM: usize = 9;
const MIC: usize = 10;
const CURSOR: usize = 11;
const LIMIT: usize = 12;
const WIDTH: usize = 13;
const RATE: usize = 14;
const PLAY: usize = 15;
const COPY: usize = 16;
const REVEAL: usize = 17;
const HOLD: usize = 18;
const AUTO: usize = 19;
const FLOAT: usize = 20;
const QUIT: usize = 21;
const STATUS: usize = 22;
const KEY: usize = 23;
const BAR: usize = 24;
const BACKGROUND: u32 = 0x1b1919;
const ORANGE: u32 = 0x306aff;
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
    set(GetDlgItem(hwnd, id as i32), s);
}
unsafe fn mark(hwnd: HWND, id: usize, selected: bool) {
    let h = GetDlgItem(hwnd, id as i32);
    SetWindowLongPtrW(h, GWLP_USERDATA, selected as isize);
    InvalidateRect(h, null_mut(), 1);
}
unsafe fn draw(d: &DRAWITEMSTRUCT) {
    let button = d.hwndItem;
    let active = GetWindowLongPtrW(button, GWLP_USERDATA) != 0;
    let dc = d.hDC;
    let record = d.CtlID as usize == RECORD;
    let down = d.itemState & ODS_SELECTED != 0;
    let background = if down {
        0x275db6
    } else if record {
        ORANGE
    } else if active {
        0x1b263e
    } else {
        0x2d2929
    };
    let fg = if IsWindowEnabled(button) == 0 {
        0x999999
    } else if record {
        BACKGROUND
    } else if active {
        0x558cff
    } else {
        0xf6f5f5
    };
    let outline = if d.itemState & ODS_FOCUS != 0 {
        0xcacaca
    } else if active || record {
        ORANGE
    } else {
        0x444040
    };
    let brush = GetStockObject(DC_BRUSH);
    let pen = GetStockObject(DC_PEN);
    let old_brush = SelectObject(dc, brush);
    let old_pen = SelectObject(dc, pen);
    let old_font = SelectObject(dc, SendMessageW(button, WM_GETFONT, 0, 0) as HGDIOBJ);
    let mut r = d.rcItem;
    SetDCBrushColor(dc, BACKGROUND);
    FillRect(dc, &r, brush);
    SetDCBrushColor(dc, background);
    SetDCPenColor(dc, outline);
    RoundRect(dc, r.left, r.top, r.right, r.bottom, 14, 14);
    SetBkMode(dc, TRANSPARENT as i32);
    SetTextColor(dc, fg);
    let mut title = [0u16; 160];
    GetWindowTextW(button, title.as_mut_ptr(), 159);
    DrawTextW(
        dc,
        title.as_ptr(),
        -1,
        &mut r,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
    );
    SelectObject(dc, old_font);
    SelectObject(dc, old_pen);
    SelectObject(dc, old_brush);
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_COMMAND => {
            if wp >> 16 == 0 || wp >> 16 == CBN_SELCHANGE as usize {
                PostMessageW(hwnd, ACTION, wp & 0xffff, 0);
            }
            0
        }
        WM_CLOSE => {
            PostMessageW(hwnd, CLOSE, 0, 0);
            0
        }
        WM_DRAWITEM => {
            if lp != 0 {
                draw(&*(lp as *const DRAWITEMSTRUCT));
            }
            1
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLORLISTBOX | WM_CTLCOLOREDIT => {
            let dc = wp as HDC;
            let bg = if msg == WM_CTLCOLORSTATIC {
                BACKGROUND
            } else {
                0x2d2929
            };
            SetBkColor(dc, bg);
            SetTextColor(dc, 0xf5f5f5);
            SetDCBrushColor(dc, bg);
            GetStockObject(DC_BRUSH) as isize
        }
        WM_NCHITTEST if GetWindowLongPtrW(hwnd, GWLP_USERDATA) == BAR as isize => {
            let hit = DefWindowProcW(hwnd, msg, wp, lp);
            if hit == HTCLIENT as isize {
                HTCAPTION as isize
            } else {
                hit
            }
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

unsafe fn menu(hwnd: HWND, p: Preferences, tray: bool, busy: bool) -> usize {
    let popup = CreatePopupMenu();
    if popup.is_null() {
        return 0;
    }
    let add = |id, title: &str, checked| {
        AppendMenuW(
            popup,
            MF_STRING | if checked { MF_CHECKED } else { 0 },
            id,
            wide(title).as_ptr(),
        );
    };
    if tray {
        add(
            RECORD,
            if busy { "Stop recording" } else { "Record" },
            false,
        );
        add(FOLDER, "Open recordings", false);
    } else {
        add(HOLD, "Hold Ctrl + Shift + R to record", p.hold);
        add(FLOAT, "Floating timer and stop button", p.capsule);
        add(AUTO, "Copy file after recording", p.auto_copy);
    }
    AppendMenuW(popup, MF_SEPARATOR, 0, null_mut());
    add(QUIT, "Quit RustReel", false);
    let mut pt = POINT::default();
    GetCursorPos(&mut pt);
    SetForegroundWindow(hwnd);
    let id = TrackPopupMenu(
        popup,
        TPM_RETURNCMD | TPM_RIGHTBUTTON,
        pt.x,
        pt.y,
        0,
        hwnd,
        null_mut(),
    );
    PostMessageW(hwnd, WM_NULL, 0, 0);
    DestroyMenu(popup);
    id as usize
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

unsafe fn selected(h: HWND, id: usize) -> usize {
    SendDlgItemMessageW(h, id as i32, CB_GETCURSEL, 0, 0) as usize
}
unsafe fn select(h: HWND, id: usize, index: usize) {
    SendDlgItemMessageW(h, id as i32, CB_SETCURSEL, index, 0);
}
unsafe fn append(h: HWND, id: usize, item: &str) {
    SendDlgItemMessageW(h, id as i32, CB_ADDSTRING, 0, wide(item).as_ptr() as isize);
}

unsafe fn choices(h: HWND, mode: usize) -> Vec<Source> {
    SendDlgItemMessageW(h, SOURCE as i32, CB_RESETCONTENT, 0, 0);
    let mut sources = vec![];
    if mode == WINDOW {
        for w in Window::enumerate().unwrap_or_default() {
            if w.process_id().ok() == Some(std::process::id()) || !w.is_valid() {
                continue;
            }
            let name = w.title().unwrap_or_default();
            if name.trim().is_empty() {
                continue;
            }
            append(h, SOURCE, &name);
            sources.push(Source::Window(w));
        }
    } else {
        let mut displays = Monitor::enumerate().unwrap_or_default();
        let primary = Monitor::primary().ok();
        displays.sort_by_key(|m| Some(*m) != primary);
        for (i, d) in displays.into_iter().enumerate() {
            append(
                h,
                SOURCE,
                &format!(
                    "Display {}    ·    {} × {}",
                    i + 1,
                    d.width().unwrap_or(0),
                    d.height().unwrap_or(0)
                ),
            );
            sources.push(Source::Display(d, None));
        }
    }
    select(h, SOURCE, 0);
    for id in DISPLAY..=REGION {
        mark(h, id, id == mode);
    }
    text(
        h,
        PICK,
        if mode == REGION {
            "Select…"
        } else {
            "Refresh"
        },
    );
    text(
        h,
        STATUS,
        if sources.is_empty() {
            "No sources available. Refresh to try again."
        } else if mode == REGION {
            "Drag a rectangle on the selected display."
        } else {
            "Ready to record  ·  H.264 MP4"
        },
    );
    enabled(h, RECORD, !sources.is_empty());
    sources
}
unsafe fn show_options(h: HWND, p: Preferences, sound: Inputs) {
    for (id, name, on) in [
        (SYSTEM, "System audio", sound.system),
        (MIC, "Microphone", sound.mic),
        (CURSOR, "Cursor", p.cursor),
    ] {
        mark(h, id, on);
        text(
            h,
            id,
            &format!("{}   {}", name, if on { "On" } else { "Off" }),
        );
    }
}
unsafe fn child(
    parent: HWND,
    class: &str,
    label: &str,
    id: usize,
    rect: [i32; 4],
    font: HFONT,
    dpi: i32,
) -> HWND {
    let [x, y, w, h] = rect.map(|z| (z * dpi + 48) / 96);
    let style = match class {
        "BUTTON" => WS_TABSTOP | BS_OWNERDRAW as u32,
        "COMBOBOX" => WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32,
        _ if id == 0 => 0,
        _ => 1, // SS_CENTER
    };
    let control = CreateWindowExW(
        0,
        wide(class).as_ptr(),
        wide(label).as_ptr(),
        WS_CHILD | WS_VISIBLE | style,
        x,
        y,
        w,
        h,
        parent,
        id as HMENU,
        GetModuleHandleW(null_mut()),
        null_mut(),
    );
    SendMessageW(control, WM_SETFONT, font as usize, 1);
    control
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
    let background = CreateSolidBrush(BACKGROUND);
    let class = WNDCLASSW {
        lpfnWndProc: Some(proc),
        hInstance: instance,
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        hbrBackground: background,
        hIcon: icon,
        lpszClassName: name.as_ptr(),
        ..Default::default()
    };
    if RegisterClassW(&class) == 0 {
        return;
    }
    let dpi = GetDpiForSystem().max(96) as i32;
    let px = |value: i32| (value * dpi + 48) / 96;
    let style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
    let mut bounds = RECT {
        left: 0,
        top: 0,
        right: px(428),
        bottom: px(508),
    };
    AdjustWindowRectExForDpi(&mut bounds, style, 0, 0, dpi as u32);
    let hwnd = CreateWindowExW(
        0,
        name.as_ptr(),
        name.as_ptr(),
        style,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        bounds.right - bounds.left,
        bounds.bottom - bounds.top,
        null_mut(),
        null_mut(),
        instance,
        null_mut(),
    );
    if hwnd.is_null() {
        return;
    }
    let bar = CreateWindowExW(
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        name.as_ptr(),
        wide("RustReel · Stop").as_ptr(),
        WS_POPUP,
        ((GetSystemMetrics(SM_CXSCREEN) - px(292)) / 2).max(0),
        px(28),
        px(292),
        px(54),
        null_mut(),
        null_mut(),
        instance,
        null_mut(),
    );
    SetWindowLongPtrW(bar, GWLP_USERDATA, BAR as isize);
    let can_float = !bar.is_null() && SetWindowDisplayAffinity(bar, WDA_EXCLUDEFROMCAPTURE) != 0;
    SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
    let font = |h, w| {
        CreateFontW(
            -px(h),
            0,
            0,
            0,
            w,
            0,
            0,
            0,
            1,
            0,
            0,
            5,
            0,
            wide("Segoe UI").as_ptr(),
        )
    };
    let normal = font(15, 400);
    let title = font(29, 700);
    let bold = font(17, 650);
    let item = |ty, label, id, r, f| child(hwnd, ty, label, id, r, f, dpi);
    item("STATIC", "RustReel", 0, [22, 15, 186, 42], title);
    item("BUTTON", "Recordings", FOLDER, [242, 17, 112, 35], normal);
    item("BUTTON", "•••", MENU, [362, 17, 44, 35], normal);
    for (i, s) in ["Display", "Window", "Region"].iter().enumerate() {
        item(
            "BUTTON",
            s,
            DISPLAY + i,
            [22 + i as i32 * 130, 71, 124, 52],
            bold,
        );
    }
    item("COMBOBOX", "", SOURCE, [22, 142, 284, 316], normal);
    item("BUTTON", "Refresh", PICK, [314, 138, 92, 34], normal);
    for (id, r) in [
        (SYSTEM, [22, 187, 190, 40]),
        (MIC, [218, 187, 188, 40]),
        (CURSOR, [22, 234, 384, 36]),
    ] {
        item("BUTTON", "", id, r, normal);
    }
    for (id, labels, index, x, w) in [
        (
            LIMIT,
            &["No limit", "5 MB", "10 MB", "25 MB", "50 MB"][..],
            LIMITS.iter().position(|v| *v == prefs.max_mb).unwrap(),
            22,
            142,
        ),
        (
            WIDTH,
            &["720p", "1080p", "1440p", "4K"][..],
            WIDTHS.iter().position(|v| *v == prefs.width).unwrap(),
            174,
            110,
        ),
        (
            RATE,
            &["30 fps", "60 fps"][..],
            usize::from(prefs.fps == 60),
            294,
            112,
        ),
    ] {
        item("COMBOBOX", "", id, [x, 289, w, 210], normal);
        for s in labels {
            append(hwnd, id, s)
        }
        select(hwnd, id, index);
    }
    item("STATIC", "", STATUS, [18, 334, 392, 39], normal);
    let registered = RegisterHotKey(hwnd, 1, MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT, 82) != 0;
    item(
        "STATIC",
        if registered {
            "Ctrl + Shift + R    ·    Global shortcut"
        } else {
            "Shortcut in use. Use Record."
        },
        KEY,
        [20, 370, 388, 23],
        normal,
    );
    item("BUTTON", "Record", RECORD, [22, 399, 384, 46], bold);
    for (i, label) in ["Play", "Copy file", "Show file"].iter().enumerate() {
        item(
            "BUTTON",
            label,
            PLAY + i,
            [22 + i as i32 * 130, 457, 124, 33],
            normal,
        );
        enabled(hwnd, PLAY + i, false);
    }
    child(bar, "STATIC", "", STATUS, [6, 16, 184, 30], bold, dpi);
    child(bar, "BUTTON", "Stop", RECORD, [196, 7, 88, 40], bold, dpi);
    let tray = tray_icon(hwnd, icon, NIM_ADD, "RustReel");
    let mut mode = DISPLAY;
    let mut sources = choices(hwnd, mode);
    let mut region: Option<Region> = None;
    show_options(hwnd, prefs, sound);
    ShowWindow(hwnd, SW_SHOW);
    let (tx, rx) = mpsc::channel();
    let mut stop = Arc::new(AtomicBool::new(false));
    let (mut busy, mut closing, mut holding) = (false, false, false);
    let mut last: Option<PathBuf> = None;
    let mut recording: Option<(Instant, PathBuf)> = None;
    let mut msg = MSG::default();
    while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
        let mut action = match msg.message {
            WM_HOTKEY => RECORD,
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
            TRAY if msg.lParam == WM_RBUTTONUP as isize => menu(hwnd, prefs, true, busy),
            _ => 0,
        };
        if action == MENU && !busy {
            action = menu(hwnd, prefs, false, false);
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
            match action {
                DISPLAY | WINDOW | REGION | PICK if action != PICK || mode != REGION => {
                    if action != PICK {
                        mode = action
                    }
                    region = None;
                    sources = choices(hwnd, mode);
                }
                SOURCE => {
                    region = None;
                    if mode == REGION {
                        text(hwnd, STATUS, "Select an area on this display.")
                    }
                }
                SYSTEM => sound.system = !sound.system,
                MIC => sound.mic = !sound.mic,
                CURSOR => prefs.cursor = !prefs.cursor,
                LIMIT => prefs.max_mb = LIMITS.get(selected(hwnd, LIMIT)).copied().unwrap_or(0),
                WIDTH => prefs.width = WIDTHS.get(selected(hwnd, WIDTH)).copied().unwrap_or(1920),
                RATE => prefs.fps = if selected(hwnd, RATE) == 1 { 60 } else { 30 },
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
                            text(
                                hwnd,
                                STATUS,
                                if copy_file(hwnd, path) {
                                    "File copied."
                                } else {
                                    "Clipboard unavailable. Try again."
                                },
                            );
                        }
                    } else {
                        text(hwnd, STATUS, "File unavailable. Open Recordings.")
                    }
                }
                _ => (),
            }
            if matches!(action, SYSTEM | MIC | CURSOR) {
                show_options(hwnd, prefs, sound)
            }
            if matches!(action, CURSOR | LIMIT | WIDTH | RATE | HOLD | AUTO | FLOAT) {
                if prefs.save(folder).is_err() {
                    text(hwnd, STATUS, "Cannot save settings beside RustReel.")
                }
            }
            if action == RECORD || (mode == REGION && action == PICK) {
                let Some(mut source) = sources.get(selected(hwnd, SOURCE)).copied() else {
                    text(hwnd, STATUS, "Select a source first.");
                    continue;
                };
                if let Source::Display(display, _) = source {
                    if mode == REGION {
                        if action == PICK || region.is_none() {
                            ShowWindow(hwnd, SW_HIDE);
                            region = picker::pick(display);
                            ShowWindow(hwnd, SW_RESTORE);
                            SetForegroundWindow(hwnd);
                            let Some(r) = region else {
                                text(hwnd, STATUS, "Selection canceled.");
                                continue;
                            };
                            text(
                                hwnd,
                                STATUS,
                                &format!("Region   ·   {} × {} px", r.width, r.height),
                            );
                            if action == PICK || msg.message == WM_HOTKEY {
                                continue;
                            }
                        }
                        source = Source::Display(display, region);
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
                for id in MENU..=REVEAL {
                    enabled(hwnd, id, false)
                }
                text(hwnd, RECORD, "Cancel");
                text(hwnd, STATUS, "Starting capture…");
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
                        recording = Some((Instant::now(), file));
                        text(hwnd, RECORD, "Stop");
                        if prefs.capsule && can_float && !stop.load(Ordering::Acquire) {
                            ShowWindow(bar, SW_SHOWNOACTIVATE);
                        }
                    }
                    Notice::Saving => {
                        recording = None;
                        ShowWindow(bar, SW_HIDE);
                        text(hwnd, RECORD, "Saving…");
                        text(hwnd, STATUS, "Finalizing MP4…");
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
                        if !closing {
                            ShowWindow(hwnd, SW_RESTORE);
                        }
                        let message = match result {
                            Ok(clip) => {
                                let size = clip.file.metadata().map_or(0, |m| m.len()) as f64 / 1e6;
                                let detail = format!(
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
                                    "Copied"
                                } else if prefs.auto_copy {
                                    "Use Copy file to retry"
                                } else {
                                    "Saved"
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
                                warning.unwrap_or_else(|| format!("{detail}\n{result}{timing}"))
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
                        text(hwnd, STATUS, &message);
                        for id in MENU..=REVEAL {
                            enabled(hwnd, id, id < PLAY || last.is_some())
                        }
                        text(hwnd, RECORD, "Record");
                    }
                }
            }
            if closing && !busy {
                break;
            }
            if let Some((start, path)) = &recording {
                let s = start.elapsed().as_secs();
                let size = path.metadata().map_or(0, |m| m.len()) as f64 / 1e6;
                let label = format!("●   {:02}:{:02}    {:.1} MB", s / 60, s % 60, size);
                text(hwnd, STATUS, &label);
                text(bar, STATUS, &label);
                set(hwnd, &label);
                if tray {
                    tray_icon(hwnd, icon, NIM_MODIFY, &format!("RustReel  {label}"));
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
    DestroyWindow(bar);
    DestroyWindow(hwnd);
    UnregisterClassW(name.as_ptr(), instance);
    DestroyIcon(icon);
    for f in [normal, title, bold] {
        DeleteObject(f);
    }
}
