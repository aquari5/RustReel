//! Physical-pixel selection over one monitor. The overlay is gone before capture starts.
use crate::{capture::Region, wide};
use std::ptr::null_mut;
use windows_capture::monitor::Monitor;
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

struct Selection {
    start: Option<POINT>,
    end: POINT,
    result: Option<Region>,
    done: bool,
}
impl Selection {
    fn rect(&self) -> Option<RECT> {
        let a = self.start?;
        Some(RECT {
            left: a.x.min(self.end.x),
            top: a.y.min(self.end.y),
            right: a.x.max(self.end.x),
            bottom: a.y.max(self.end.y),
        })
    }
}
unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let data = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Selection;
    if data.is_null() {
        return DefWindowProcW(hwnd, msg, wp, lp);
    }
    let point = || {
        let mut area = RECT::default();
        GetClientRect(hwnd, &mut area);
        POINT {
            x: (lp as i16 as i32).clamp(0, area.right),
            y: ((lp >> 16) as i16 as i32).clamp(0, area.bottom),
        }
    };
    match msg {
        WM_LBUTTONDOWN => {
            SetCapture(hwnd);
            let p = point();
            (*data).start = Some(p);
            (*data).end = p;
        }
        WM_MOUSEMOVE if (*data).start.is_some() => {
            (*data).end = point();
            InvalidateRect(hwnd, null_mut(), 0);
        }
        WM_LBUTTONUP if (*data).start.is_some() => {
            (*data).end = point();
            let rect = (*data).rect().unwrap();
            let width = (rect.right - rect.left) as u32;
            let height = (rect.bottom - rect.top) as u32;
            if width >= 16 && height >= 16 {
                (*data).result = Some(Region {
                    x: rect.left as u32,
                    y: rect.top as u32,
                    width,
                    height,
                });
                (*data).done = true;
            }
            (*data).start = None;
            ReleaseCapture();
            InvalidateRect(hwnd, null_mut(), 0);
        }
        WM_KEYDOWN if wp == VK_ESCAPE as usize => {
            (*data).done = true;
        }
        WM_RBUTTONDOWN | WM_CLOSE | WM_KILLFOCUS => {
            (*data).done = true;
        }
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut paint);
            let mut r = RECT::default();
            GetClientRect(hwnd, &mut r);
            FillRect(dc, &r, GetStockObject(BLACK_BRUSH));
            let text = if let Some(rect) = (*data).rect() {
                let key = CreateSolidBrush(0xff00ff);
                FillRect(dc, &rect, key);
                DeleteObject(key);
                let brush = CreateSolidBrush(0x2780ff);
                FrameRect(dc, &rect, brush);
                DeleteObject(brush);
                format!("{} × {} px", rect.right - rect.left, rect.bottom - rect.top)
            } else {
                "Drag to select a region   •   Esc to cancel".to_owned()
            };
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(dc, 0xffffff);
            r.top += 20;
            DrawTextW(
                dc,
                wide(&text).as_ptr(),
                -1,
                &mut r,
                DT_CENTER | DT_SINGLELINE,
            );
            EndPaint(hwnd, &paint);
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    0
}

pub unsafe fn pick(display: Monitor) -> Option<Region> {
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if GetMonitorInfoW(display.as_raw_hmonitor(), &mut info) == 0 {
        return None;
    }
    let r = info.rcMonitor;
    let instance = GetModuleHandleW(null_mut());
    let name = wide("RustReel.Region");
    let class = WNDCLASSW {
        lpfnWndProc: Some(procedure),
        hInstance: instance,
        hCursor: LoadCursorW(null_mut(), IDC_CROSS),
        lpszClassName: name.as_ptr(),
        ..Default::default()
    };
    RegisterClassW(&class);
    let hwnd = CreateWindowExW(
        WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
        name.as_ptr(),
        wide("Select a region").as_ptr(),
        WS_POPUP,
        r.left,
        r.top,
        r.right - r.left,
        r.bottom - r.top,
        null_mut(),
        null_mut(),
        instance,
        null_mut(),
    );
    if hwnd.is_null() {
        return None;
    }
    let mut data = Selection {
        start: None,
        end: POINT::default(),
        result: None,
        done: false,
    };
    SetWindowLongPtrW(hwnd, GWLP_USERDATA, (&raw mut data) as isize);
    SetLayeredWindowAttributes(hwnd, 0xff00ff, 116, LWA_COLORKEY | LWA_ALPHA);
    ShowWindow(hwnd, SW_SHOW);
    SetForegroundWindow(hwnd);
    SetFocus(hwnd);
    let mut msg = MSG::default();
    while !data.done {
        if GetMessageW(&mut msg, null_mut(), 0, 0) <= 0 {
            break;
        }
        if msg.message == WM_HOTKEY {
            continue;
        }
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
    DestroyWindow(hwnd);
    UnregisterClassW(name.as_ptr(), instance);
    data.result
}
