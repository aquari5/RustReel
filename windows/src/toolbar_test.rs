//! Render our own hidden controls with the same paint functions as WM_DRAWITEM.
//! No desktop pixels or changes to capture exclusion are involved.
use super::*;

unsafe fn render(hwnd: HWND, name: &str) {
    let mut bounds = RECT::default();
    GetClientRect(hwnd, &mut bounds);
    let (w, h) = (bounds.right, bounds.bottom);
    let reference = GetDC(hwnd);
    let dc = CreateCompatibleDC(reference);
    let bitmap = CreateCompatibleBitmap(reference, w, h);
    let old = SelectObject(dc, bitmap);
    let mask = CreateRectRgn(0, 0, w, h);
    assert_ne!(GetWindowRgn(hwnd, mask), 0);
    clear(dc, &bounds, 0xcacace);
    SelectClipRgn(dc, mask);
    surface(hwnd, dc);
    let mut child = GetWindow(hwnd, GW_CHILD);
    while !child.is_null() {
        if GetWindowLongW(child, GWL_STYLE) as u32 & WS_VISIBLE != 0 {
            let mut r = RECT::default();
            GetWindowRect(child, &mut r);
            let mut pt = POINT {
                x: r.left,
                y: r.top,
            };
            ScreenToClient(hwnd, &mut pt);
            let mut local = RECT::default();
            GetClientRect(child, &mut local);
            let (cw, ch) = (local.right, local.bottom);
            assert!(
                pt.x >= 0 && pt.y >= 0 && pt.x + cw <= w && pt.y + ch <= h,
                "control outside panel"
            );
            let button = CreateCompatibleDC(reference);
            let pixels = CreateCompatibleBitmap(reference, cw, ch);
            let save = SelectObject(button, pixels);
            draw(&DRAWITEMSTRUCT {
                CtlID: GetDlgCtrlID(child) as u32,
                hwndItem: child,
                hDC: button,
                rcItem: local,
                ..Default::default()
            });
            assert_ne!(BitBlt(dc, pt.x, pt.y, cw, ch, button, 0, 0, SRCCOPY), 0);
            SelectObject(button, save);
            DeleteObject(pixels);
            DeleteDC(button);
        }
        child = GetWindow(child, GW_HWNDNEXT);
    }
    let scale = GetDpiForWindow(hwnd) as f32 / 96.;
    let px = |v: f32| (v * scale).round() as i32;
    assert_eq!(
        GetPixel(dc, px(46.), h - px(32.)),
        bgr(COLORS.get().surface)
    );
    assert_ne!(
        GetPixel(dc, px(541.), h - px(32.)),
        bgr(COLORS.get().surface)
    );
    SelectObject(dc, old);
    DeleteObject(mask);
    DeleteDC(dc);
    ReleaseDC(hwnd, reference);

    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join(".local/toolbar");
    std::fs::create_dir_all(&dir).unwrap();
    let file = wide(dir.join(name).to_str().unwrap());
    let mut image = null_mut();
    let png = windows_sys::core::GUID::from_u128(0x557cf406_1a04_11d3_9a73_0000f81ef32e);
    assert_eq!(
        GdipCreateBitmapFromHBITMAP(bitmap, null_mut(), &mut image),
        0
    );
    assert_eq!(
        GdipSaveImageToFile(image.cast(), file.as_ptr(), &png, null_mut()),
        0
    );
    GdipDisposeImage(image.cast());
    DeleteObject(bitmap);
    println!("Layout {name} {w} {h}");
}

#[test]
#[ignore = "Requires a Win32 desktop"]
fn toolbar() {
    unsafe {
        let _graphics = Graphics::start().expect("GDI+");
        let name = wide("RustReel.LayoutTest");
        let instance = GetModuleHandleW(null_mut());
        let class = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance,
            lpszClassName: name.as_ptr(),
            ..Default::default()
        };
        assert_ne!(RegisterClassW(&class), 0);
        let h = CreateWindowExW(
            0,
            name.as_ptr(),
            name.as_ptr(),
            WS_POPUP,
            40,
            120,
            644,
            64,
            null_mut(),
            null_mut(),
            instance,
            null_mut(),
        );
        assert!(!h.is_null());
        let _tips = panel::build(h, null_mut(), true);
        text(h, SOURCE, "Main display");
        mark(h, DISPLAY, true);
        show_options(h, Inputs::default());
        COLORS.set(LIGHT);
        render(h, "windows.png");
        COLORS.set(DARK);
        show_options(
            h,
            Inputs {
                mic: true,
                system: true,
            },
        );
        render(h, "windows-dark.png");
        for id in PLAY..=REVEAL {
            enabled(h, id, true);
        }
        text(
            h,
            STATUS,
            "Copied to clipboard\n1920 × 1080   ·   8.0 s   ·   1.4 MB",
        );
        render(h, "windows-done.png");
        panel::release_fonts(h);
        DestroyWindow(h);
        UnregisterClassW(name.as_ptr(), instance);
    }
}
