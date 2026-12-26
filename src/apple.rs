//! C ABI for the main-thread AppKit controller. The path pointer lasts until
//! the next begin/finish or until the controller releases the bridge.
use super::*;
use std::ffi::{c_char, CStr, CString};
pub struct Bridge {
    recorder: Session,
    name: CString,
}
impl Bridge {
    fn publish(&mut self) -> *const c_char {
        self.name = CString::new(self.recorder.path().as_os_str().as_encoded_bytes()).unwrap();
        self.name.as_ptr()
    }
}
#[no_mangle]
pub unsafe extern "C" fn rr_new(root: *const c_char) -> *mut Bridge {
    let path = PathBuf::from(CStr::from_ptr(root).to_string_lossy().into_owned());
    Box::into_raw(Box::new(Bridge {
        recorder: Session::new(path),
        name: CString::default(),
    }))
}
#[no_mangle]
pub unsafe extern "C" fn rr_free(p: *mut Bridge) {
    drop(Box::from_raw(p))
}
#[no_mangle]
pub unsafe extern "C" fn rr_phase(p: &Bridge) -> u32 {
    p.recorder.phase as u32
}
#[no_mangle]
pub unsafe extern "C" fn rr_begin(p: &mut Bridge, date: *const c_char) -> *const c_char {
    if p.recorder
        .begin(&CStr::from_ptr(date).to_string_lossy())
        .is_ok()
    {
        p.publish()
    } else {
        std::ptr::null()
    }
}
#[no_mangle]
pub extern "C" fn rr_started(p: &mut Bridge) -> bool {
    p.recorder.started()
}
#[no_mangle]
pub extern "C" fn rr_elapsed(p: &Bridge) -> u64 {
    p.recorder.elapsed()
}
#[no_mangle]
pub extern "C" fn rr_stop(p: &mut Bridge) -> bool {
    p.recorder.stop()
}
#[no_mangle]
pub extern "C" fn rr_abort(p: &mut Bridge) {
    p.recorder.abort()
}
#[no_mangle]
pub extern "C" fn rr_finish(p: &mut Bridge) -> *const c_char {
    if p.recorder.finish().is_ok() {
        p.publish()
    } else {
        std::ptr::null()
    }
}
#[no_mangle]
pub extern "C" fn rr_size(w: u32, h: u32, limit: u32) -> u64 {
    let (x, y) = dimensions(w, h, limit);
    (x as u64) << 32 | y as u64
}
#[no_mangle]
pub extern "C" fn rr_bitrate(bytes: u64, ms: u64, audio: u32, pass: u32) -> u32 {
    video_budget(bytes, ms, audio, pass).unwrap_or_default()
}
#[no_mangle]
pub unsafe extern "C" fn rr_check(path: *const c_char) -> bool {
    check_mp4(Path::new(CStr::from_ptr(path).to_string_lossy().as_ref())).is_ok()
}
