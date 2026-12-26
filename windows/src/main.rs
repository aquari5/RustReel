#![windows_subsystem = "windows"]
//! Win32 control window, Windows Graphics Capture, local H.264 and CF_HDROP.
mod audio;
mod capture;
mod media;
#[cfg(test)]
mod native_tests;
use rustreel::Session;
use std::{
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    process::Command,
    ptr::null_mut,
    sync::{mpsc, Arc, Mutex},
    thread,
    time::{Instant, SystemTime},
};
use windows_capture::{
    capture::{Context, GraphicsCaptureApiHandler},
    encoder::{AudioSettingsBuilder, ContainerSettingsBuilder, VideoEncoder, VideoSettingsBuilder},
    frame::Frame,
    graphics_capture_api::InternalCaptureControl,
    graphics_capture_picker::GraphicsCapturePicker,
    settings::*,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{
        DataExchange::*, LibraryLoader::GetModuleHandleW, Memory::*, Threading::GetCurrentThreadId,
    },
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

const SS_CENTER: u32 = 1;
type Error = Box<dyn std::error::Error + Send + Sync>;
enum Notice {
    Ready(u32),
    Finished(Result<Option<PathBuf>, String>),
}
struct Request {
    file: PathBuf,
    tx: mpsc::Sender<Notice>,
    finish: Arc<Mutex<Result<(), String>>>,
}
struct Capture {
    req: Request,
    thread_id: u32,
    enc: Option<VideoEncoder>,
    size: (u32, u32),
}
impl GraphicsCaptureApiHandler for Capture {
    type Flags = Request;
    type Error = Error;
    fn new(ctx: Context<Request>) -> Result<Self, Error> {
        Ok(Self {
            req: ctx.flags,
            thread_id: unsafe { GetCurrentThreadId() },
            enc: None,
            size: (0, 0),
        })
    }
    fn on_frame_arrived(
        &mut self,
        frame: &mut Frame,
        control: InternalCaptureControl,
    ) -> Result<(), Error> {
        let size = (frame.width(), frame.height());
        if let Some(enc) = &mut self.enc {
            if self.size != size {
                control.stop();
                return Ok(());
            }
            enc.send_frame(frame)?;
        } else {
            let mut enc = VideoEncoder::new(
                VideoSettingsBuilder::new(size.0, size.1)
                    .bitrate(8_000_000)
                    .frame_rate(60),
                AudioSettingsBuilder::default().disabled(true),
                ContainerSettingsBuilder::default(),
                &self.req.file,
            )?;
            enc.send_frame(frame)?;
            self.size = size;
            self.enc = Some(enc);
            self.req.tx.send(Notice::Ready(self.thread_id))?;
        }
        Ok(())
    }
}
impl Drop for Capture {
    fn drop(&mut self) {
        if let Some(enc) = self.enc.take() {
            *self.req.finish.lock().unwrap() = enc.finish().map_err(|e| e.to_string());
        }
    }
}
fn record(root: PathBuf, tx: mpsc::Sender<Notice>) -> Result<Option<PathBuf>, Error> {
    let Some(item) = GraphicsCapturePicker::pick_item()? else {
        return Ok(None);
    };
    let mut session = Session::new(root);
    let stamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)?
        .as_secs()
        .to_string();
    let file = session.begin(&stamp)?.to_path_buf();
    let finish = Arc::new(Mutex::new(Err("No video frames received".into())));
    let request = Request {
        file,
        tx,
        finish: finish.clone(),
    };
    let settings = Settings::new(
        item,
        CursorCaptureSettings::Default,
        DrawBorderSettings::Default,
        SecondaryWindowSettings::Default,
        MinimumUpdateIntervalSettings::Default,
        DirtyRegionSettings::Default,
        ColorFormat::Rgba8,
        request,
    );
    session.started();
    if let Err(e) = Capture::start(settings) {
        session.abort();
        return Err(format!("Capture failed: {e}").into());
    }
    session.stop();
    let result = finish.lock().unwrap().clone();
    if let Err(e) = result {
        session.abort();
        return Err(e.into());
    }
    Ok(Some(session.finish()?.to_owned()))
}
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
unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_COMMAND => {
            PostMessageW(hwnd, WM_APP + 1, wp & 0xffff, 0);
            0
        }
        WM_CLOSE => {
            PostMessageW(hwnd, WM_APP + 2, 0, 0);
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
unsafe fn label(hwnd: HWND, s: &str) {
    SetWindowTextW(hwnd, wide(s).as_ptr());
}
unsafe fn child(
    parent: HWND,
    class: &str,
    text: &str,
    id: usize,
    y: i32,
    height: i32,
    font: HFONT,
) -> HWND {
    let h = CreateWindowExW(
        0,
        wide(class).as_ptr(),
        wide(text).as_ptr(),
        WS_CHILD | WS_VISIBLE | if id == 0 { SS_CENTER } else { WS_TABSTOP },
        20,
        y,
        360,
        height,
        parent,
        id as HMENU,
        GetModuleHandleW(null_mut()),
        null_mut(),
    );
    SendMessageW(h, WM_SETFONT, font as usize, 1);
    h
}
fn main() {
    unsafe { run() }
}
unsafe fn run() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let root = exe.parent().unwrap().join("Recordings");
    let instance = GetModuleHandleW(null_mut());
    let name = wide("RustReel");
    let class = WNDCLASSW {
        lpfnWndProc: Some(proc),
        hInstance: instance,
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        hbrBackground: (COLOR_WINDOW + 1) as HBRUSH,
        lpszClassName: name.as_ptr(),
        ..Default::default()
    };
    if RegisterClassW(&class) == 0 {
        return;
    }
    let hwnd = CreateWindowExW(
        0,
        name.as_ptr(),
        name.as_ptr(),
        WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        418,
        310,
        null_mut(),
        null_mut(),
        instance,
        null_mut(),
    );
    if hwnd.is_null() {
        return;
    }
    let font = |h, w| {
        CreateFontW(
            h,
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
    let body = font(-16, 400);
    let bold = font(-26, 700);
    child(hwnd, "STATIC", "RustReel", 0, 16, 36, bold);
    let status = child(hwnd, "STATIC", "MP4   •   Video only", 0, 62, 46, body);
    let button = child(
        hwnd,
        "BUTTON",
        "Choose a display or window",
        1,
        115,
        44,
        body,
    );
    child(hwnd, "BUTTON", "Open recordings", 2, 168, 34, body);
    let reg = RegisterHotKey(hwnd, 1, MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT, 82) != 0;
    child(
        hwnd,
        "STATIC",
        if reg {
            "Ctrl + Shift + R    •    start / stop"
        } else {
            "Shortcut in use. Use the button."
        },
        0,
        218,
        27,
        body,
    );
    ShowWindow(hwnd, SW_SHOW);
    let mut msg = MSG::default();
    let (tx, rx) = mpsc::channel();
    let (mut busy, mut worker, mut stopping, mut closing) = (false, 0u32, false, false);
    let mut since = Instant::now();
    while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
        if msg.message == WM_APP + 2 {
            if !busy {
                break;
            }
            closing = true;
        }
        if msg.message == WM_APP + 1 && msg.wParam == 2 {
            if std::fs::create_dir_all(&root).is_ok() {
                let _ = Command::new("explorer.exe").arg(&root).spawn();
            }
        }
        if msg.message == WM_HOTKEY || (msg.message == WM_APP + 1 && msg.wParam == 1) || closing {
            if !busy {
                busy = true;
                label(button, "Selecting…");
                label(status, "Select a source in the Windows picker.");
                SetTimer(hwnd, 1, 150, None);
                let (tx, root) = (tx.clone(), root.clone());
                thread::spawn(move || {
                    let result = record(root, tx.clone()).map_err(|e| e.to_string());
                    let _ = tx.send(Notice::Finished(result));
                });
            } else if worker != 0 && !stopping {
                if PostThreadMessageW(worker, WM_QUIT, 0, 0) != 0 {
                    stopping = true;
                    label(button, "Saving…");
                }
            }
        }
        if msg.message == WM_TIMER {
            while let Ok(event) = rx.try_recv() {
                match event {
                    Notice::Ready(id) => {
                        worker = id;
                        since = Instant::now();
                        label(button, "Stop");
                        if reg {
                            ShowWindow(hwnd, SW_MINIMIZE);
                        }
                    }
                    Notice::Finished(result) => {
                        KillTimer(hwnd, 1);
                        worker = 0;
                        busy = false;
                        stopping = false;
                        label(button, "Choose a display or window");
                        let text = match result {
                            Ok(Some(p)) => {
                                if copy_file(hwnd, &p) {
                                    "MP4 saved and copied to clipboard."
                                } else {
                                    "MP4 saved in Recordings."
                                }
                            }
                            Ok(None) => "Selection canceled.",
                            Err(e) => {
                                MessageBoxW(
                                    hwnd,
                                    wide(&e).as_ptr(),
                                    name.as_ptr(),
                                    MB_OK | MB_ICONWARNING,
                                );
                                "Could not save a complete clip."
                            }
                        };
                        label(status, text);
                        label(hwnd, "RustReel");
                        ShowWindow(hwnd, SW_RESTORE);
                        if closing {
                            PostMessageW(hwnd, WM_APP + 2, 0, 0);
                        }
                    }
                }
            }
            if worker != 0 && !stopping {
                let s = since.elapsed().as_secs();
                let text = format!("Recording   {:02}:{:02}", s / 60, s % 60);
                label(status, &text);
                label(hwnd, &text);
            }
        }
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    if reg {
        UnregisterHotKey(hwnd, 1);
    }
    DestroyWindow(hwnd);
    DeleteObject(body);
    DeleteObject(bold);
}
