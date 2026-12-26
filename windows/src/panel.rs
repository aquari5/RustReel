//! Native buttons keep keyboard navigation, standard menus and assistive names.
//! The toolbar can grow upwards to show an error or the latest clip.
use super::*;
use windows_sys::Win32::UI::Controls::{
    InitCommonControls, TOOLTIPS_CLASSW, TTF_IDISHWND, TTF_SUBCLASS, TTM_ADDTOOLW, TTS_ALWAYSTIP,
    TTS_NOPREFIX, TTTOOLINFOW, WM_MOUSELEAVE,
};

pub const SIZE: (i32, i32) = (644, 64);
const EXTRA: i32 = 58;
pub const TIMER: (i32, i32) = (212, 46);

pub unsafe fn is_bar(h: HWND) -> bool {
    GetWindowLongPtrW(h, GWLP_USERDATA) == BAR as isize
}

unsafe extern "system" fn hover(
    h: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    if msg == WM_MOUSEMOVE || msg == WM_MOUSELEAVE {
        let flags = GetWindowLongPtrW(h, GWLP_USERDATA);
        let inside = msg == WM_MOUSEMOVE;
        if inside != (flags & 2 != 0) {
            if inside {
                let mut tracking = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: h,
                    ..Default::default()
                };
                TrackMouseEvent(&mut tracking);
            }
            SetWindowLongPtrW(h, GWLP_USERDATA, flags ^ 2);
            InvalidateRect(h, null_mut(), 0);
        }
    }
    DefSubclassProc(h, msg, wp, lp)
}

pub unsafe fn hit(h: HWND, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let hit = DefWindowProcW(h, WM_NCHITTEST, wp, lp);
    if hit == HTCLIENT as isize {
        let mut pt = POINT {
            x: lp as i16 as i32,
            y: (lp >> 16) as i16 as i32,
        };
        ScreenToClient(h, &mut pt);
        let over = ChildWindowFromPointEx(h, pt, CWP_SKIPINVISIBLE | CWP_SKIPDISABLED);
        if over == h || GetDlgCtrlID(over) == STATUS as i32 {
            return HTCAPTION as isize;
        }
    }
    hit
}

unsafe fn control(h: HWND, id: usize, label: &str) -> HWND {
    let (class, style) = if id == STATUS {
        ("STATIC", 0x000d) // SS_OWNERDRAW
    } else {
        ("BUTTON", WS_TABSTOP | BS_OWNERDRAW as u32)
    };
    let child = CreateWindowExW(
        0,
        wide(class).as_ptr(),
        wide(label).as_ptr(),
        WS_CHILD | style,
        0,
        0,
        1,
        1,
        h,
        id as HMENU,
        GetModuleHandleW(null_mut()),
        null_mut(),
    );
    if id != STATUS {
        SetWindowSubclass(child, Some(hover), 1, 0);
    }
    child
}

pub unsafe fn build(h: HWND, bar: HWND, registered: bool) -> Vec<Vec<u16>> {
    InitCommonControls();
    let tips = CreateWindowExW(
        WS_EX_TOPMOST,
        TOOLTIPS_CLASSW,
        null_mut(),
        WS_POPUP | TTS_ALWAYSTIP | TTS_NOPREFIX,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        h,
        null_mut(),
        GetModuleHandleW(null_mut()),
        null_mut(),
    );
    let mut strings = Vec::new();
    for (id, label, tip) in [
        (HIDE, "Close", "Close panel (Esc)"),
        (DISPLAY, "Display", "Display"),
        (WINDOW, "Window", "Window"),
        (REGION, "Region", "Region"),
        (SOURCE, "Choose source", "Change capture source"),
        (SYSTEM, "System audio", "Toggle system audio"),
        (MIC, "Microphone", "Toggle microphone"),
        (MENU, "Options", "Recording options"),
        (
            RECORD,
            "Record",
            if registered {
                "Record or stop (Ctrl + Shift + R)"
            } else {
                "Record or stop"
            },
        ),
        (PLAY, "Play", "Play"),
        (COPY, "Copy file", "Copy file"),
        (REVEAL, "Show file", "Show file in Explorer"),
        (DISMISS, "Dismiss", "Dismiss"),
    ] {
        let child = control(h, id, label);
        strings.push(wide(tip));
        let tool = TTTOOLINFOW {
            cbSize: std::mem::size_of::<TTTOOLINFOW>() as u32,
            hwnd: h,
            uFlags: TTF_IDISHWND | TTF_SUBCLASS,
            uId: child as usize,
            lpszText: strings.last_mut().unwrap().as_mut_ptr(),
            ..Default::default()
        };
        SendMessageW(tips, TTM_ADDTOOLW, 0, &tool as *const _ as isize);
    }
    control(h, STATUS, "");
    for id in PLAY..=REVEAL {
        enabled(h, id, false);
    }
    if !bar.is_null() {
        control(bar, STATUS, "");
        control(bar, RECORD, "Stop");
        layout(bar, true, None);
    }
    layout(h, true, None);
    strings
}

unsafe fn font(h: HWND, id: usize, dpi: i32, bar: bool) {
    let big = id == RECORD || bar;
    let size = if big { 15 } else { 14 };
    let f = CreateFontW(
        -(size * dpi + 48) / 96,
        0,
        0,
        0,
        if big { 600 } else { 450 },
        0,
        0,
        0,
        1,
        0,
        0,
        5,
        0,
        wide("Segoe UI").as_ptr(),
    );
    let old = SendMessageW(h, WM_GETFONT, 0, 0);
    SendMessageW(h, WM_SETFONT, f as usize, 0);
    if old != 0 {
        DeleteObject(old as HGDIOBJ);
    }
}

pub unsafe fn release_fonts(parent: HWND) {
    if parent.is_null() {
        return;
    }
    let mut h = GetWindow(parent, GW_CHILD);
    while !h.is_null() {
        let f = SendMessageW(h, WM_GETFONT, 0, 0);
        if f != 0 {
            SendMessageW(h, WM_SETFONT, 0, 0);
            DeleteObject(f as HGDIOBJ);
        }
        h = GetWindow(h, GW_HWNDNEXT);
    }
}

pub unsafe fn layout(h: HWND, update_fonts: bool, suggested: Option<RECT>) {
    if GetDlgItem(h, RECORD as i32).is_null() {
        return;
    }
    let dpi = GetDpiForWindow(h).max(96) as i32;
    let px = |n: i32| (n * dpi + 48) / 96;
    let bar = is_bar(h);
    let status = GetDlgItem(h, STATUS as i32);
    let detail = !bar && GetWindowTextLengthW(status) > 0;
    let clip = detail && IsWindowEnabled(GetDlgItem(h, COPY as i32)) != 0;
    let dy = if detail { EXTRA } else { 0 };
    let (w, basic) = if bar { TIMER } else { SIZE };
    let (width, height) = (px(w), px(basic + dy));
    let mut area = RECT::default();
    GetWindowRect(h, &mut area);
    if let Some(bounds) = suggested {
        area = bounds;
    }
    let mut monitor = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let mut y = area.bottom - height;
    if GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut monitor) != 0 {
        y = y.max(monitor.rcWork.top);
    }
    SetWindowPos(
        h,
        null_mut(),
        area.left,
        y,
        width,
        height,
        SWP_NOZORDER | SWP_NOACTIVATE,
    );
    let radius = if bar { height } else { px(46) };
    let region = CreateRoundRectRgn(0, 0, width + 1, height + 1, radius, radius);
    if !region.is_null() && SetWindowRgn(h, region, 1) == 0 {
        DeleteObject(region);
    }
    let place = |id: usize, x: i32, y: i32, w: i32, height: i32, visible: bool| {
        let child = GetDlgItem(h, id as i32);
        if update_fonts {
            font(child, id, dpi, bar);
        }
        SetWindowPos(
            child,
            null_mut(),
            px(x),
            px(y),
            px(w),
            px(height),
            SWP_NOZORDER
                | SWP_NOACTIVATE
                | if visible {
                    SWP_SHOWWINDOW
                } else {
                    SWP_HIDEWINDOW
                },
        );
    };
    if bar {
        place(STATUS, 12, 4, 157, 38, true);
        place(RECORD, 171, 6, 34, 34, true);
    } else {
        for (id, x, w) in [
            (HIDE, 6, 38),
            (DISPLAY, 59, 38),
            (WINDOW, 99, 38),
            (REGION, 139, 38),
            (SOURCE, 179, 145),
            (SYSTEM, 339, 38),
            (MIC, 377, 38),
            (MENU, 430, 83),
        ] {
            place(id, x, dy + 13, w, 38, true);
        }
        place(RECORD, 527, dy + 11, 106, 42, true);
        place(STATUS, 20, 6, if clip { 425 } else { 555 }, 45, detail);
        place(PLAY, 455, 10, 38, 38, clip);
        place(COPY, 498, 10, 38, 38, clip);
        place(REVEAL, 541, 10, 38, 38, clip);
        place(DISMISS, 593, 10, 38, 38, detail);
    }
    RedrawWindow(h, null_mut(), null_mut(), RDW_INVALIDATE | RDW_ALLCHILDREN);
}
