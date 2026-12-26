//! DPI-scaled GDI+ drawing for native Win32 buttons. No icon fonts required.
#[cfg(test)]
#[path = "toolbar_test.rs"]
mod toolbar_test;

use super::*;
use windows_sys::Win32::{
    Graphics::GdiPlus::*,
    System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD},
};

pub struct Graphics(usize);
impl Graphics {
    pub unsafe fn start() -> Option<Self> {
        let input = GdiplusStartupInput {
            GdiplusVersion: 1,
            SuppressExternalCodecs: 1,
            ..Default::default()
        };
        let mut token = 0;
        (GdiplusStartup(&mut token, &input, null_mut()) == 0).then(|| Self(token))
    }
}
impl Drop for Graphics {
    fn drop(&mut self) {
        unsafe { GdiplusShutdown(self.0) }
    }
}

#[derive(Clone, Copy)]
struct Palette {
    surface: u32,
    text: u32,
    muted: u32,
    selected: u32,
    hover: u32,
    line: u32,
}

const LIGHT: Palette = Palette {
    surface: 0xf9f9fa,
    text: 0x222225,
    muted: 0x747478,
    selected: 0xe2e2e4,
    hover: 0xeaeaed,
    line: 0xdddddf,
};
const DARK: Palette = Palette {
    surface: 0x262628,
    text: 0xf8f8f9,
    muted: 0xb1b1b5,
    selected: 0x424244,
    hover: 0x353538,
    line: 0x454548,
};

thread_local! {
    static COLORS: std::cell::Cell<Palette> = const { std::cell::Cell::new(LIGHT) };
}

pub unsafe fn theme() {
    let mut light: u32 = 1;
    let mut len = 4;
    RegGetValueW(
        HKEY_CURRENT_USER,
        wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize").as_ptr(),
        wide("AppsUseLightTheme").as_ptr(),
        RRF_RT_REG_DWORD,
        null_mut(),
        (&mut light as *mut u32).cast(),
        &mut len,
    );
    COLORS.set(if light == 0 { DARK } else { LIGHT });
}

fn bgr(rgb: u32) -> u32 {
    rgb.swap_bytes() >> 8
}
const RED: u32 = 0xff4937;

struct Pen {
    dc: *mut GpGraphics,
    pen: *mut GpPen,
    fill: *mut GpSolidFill,
}

impl Drop for Pen {
    fn drop(&mut self) {
        unsafe {
            GdipDeletePen(self.pen);
            GdipDeleteBrush(self.fill.cast());
            GdipDeleteGraphics(self.dc);
        }
    }
}

impl Pen {
    unsafe fn new(hdc: HDC, scale: f32, ink: u32) -> Self {
        let mut p = Self {
            dc: null_mut(),
            pen: null_mut(),
            fill: null_mut(),
        };
        GdipCreateFromHDC(hdc, &mut p.dc);
        GdipSetSmoothingMode(p.dc, SmoothingModeAntiAlias);
        GdipScaleWorldTransform(p.dc, scale, scale, MatrixOrderPrepend);
        GdipCreatePen1(0xff000000 | ink, 1.7, UnitPixel, &mut p.pen);
        GdipSetPenLineCap197819(p.pen, LineCapRound, LineCapRound, DashCapRound);
        GdipSetPenLineJoin(p.pen, LineJoinRound);
        GdipCreateSolidFill(0xff000000 | ink, &mut p.fill);
        p
    }
    unsafe fn color(&self, rgb: u32) {
        GdipSetSolidFillColor(self.fill, 0xff000000 | rgb);
    }
    unsafe fn rect(&self, x: f32, y: f32, w: f32, h: f32, r: f32, fill: Option<u32>) {
        let mut path = null_mut();
        GdipCreatePath(FillModeWinding, &mut path);
        let d = 2. * r;
        for (u, v, angle) in [
            (x, y, 180.),
            (x + w - d, y, 270.),
            (x + w - d, y + h - d, 0.),
            (x, y + h - d, 90.),
        ] {
            GdipAddPathArc(path, u, v, d, d, angle, 90.);
        }
        GdipClosePathFigure(path);
        if let Some(color) = fill {
            self.color(color);
            GdipFillPath(self.dc, self.fill.cast(), path);
        } else {
            GdipDrawPath(self.dc, self.pen, path);
        }
        GdipDeletePath(path);
    }
    unsafe fn dot(&self, x: f32, y: f32, r: f32, fill: u32) {
        self.color(fill);
        GdipFillEllipse(self.dc, self.fill.cast(), x - r, y - r, 2. * r, 2. * r);
    }
    unsafe fn line(&self, points: &[(f32, f32)]) {
        for slice in points.windows(2) {
            GdipDrawLine(
                self.dc, self.pen, slice[0].0, slice[0].1, slice[1].0, slice[1].1,
            );
        }
    }
    unsafe fn arc(&self, x: f32, y: f32, r: f32, start: f32, angle: f32) {
        GdipDrawArc(
            self.dc,
            self.pen,
            x - r,
            y - r,
            2. * r,
            2. * r,
            start,
            angle,
        );
    }
    unsafe fn translate(&self, x: f32, y: f32) {
        GdipTranslateWorldTransform(self.dc, x, y, MatrixOrderPrepend);
    }
    // A logical 22 × 22 box. Toggle states change the shape as well as color.
    unsafe fn icon(&self, id: usize, checked: bool, ink: u32, colors: Palette) {
        match id {
            HIDE => {
                self.dot(11., 11., 9., colors.selected);
                self.line(&[(8., 8.), (14., 14.)]);
                self.line(&[(14., 8.), (8., 14.)]);
            }
            DISPLAY => {
                self.rect(2., 3., 18., 13., 1.8, None);
                self.line(&[(11., 16.), (11., 19.)]);
                self.line(&[(7.5, 19.), (14.5, 19.)]);
            }
            WINDOW => {
                self.rect(2., 4., 18., 14., 2.7, None);
                for x in [5., 8., 11.] {
                    self.dot(x, 7.3, 0.82, ink);
                }
            }
            REGION => {
                for _ in 0..4 {
                    self.line(&[(3., 7.), (3., 5.)]);
                    self.arc(5., 5., 2., 180., 90.);
                    self.line(&[(5., 3.), (7., 3.)]);
                    self.translate(22., 0.);
                    GdipRotateWorldTransform(self.dc, 90., MatrixOrderPrepend);
                }
            }
            SYSTEM if checked => {
                self.line(&[
                    (11., 4.),
                    (6., 8.),
                    (2.5, 8.),
                    (2.5, 14.),
                    (6., 14.),
                    (11., 18.),
                    (11., 4.),
                ]);
                self.arc(10.5, 11., 5., -42., 84.);
                self.arc(10.5, 11., 9., -42., 84.);
            }
            SYSTEM => {
                self.line(&[(9., 6.), (12., 3.7), (12., 9.)]);
                self.line(&[
                    (5., 8.),
                    (3., 8.),
                    (3., 14.),
                    (6.5, 14.),
                    (12., 18.),
                    (12., 15.),
                ]);
                self.line(&[(3., 3.), (19., 19.)]);
            }
            MIC => {
                if checked {
                    self.rect(8., 2., 6., 12., 3., None);
                    self.arc(11., 10.5, 6.5, 0., 180.);
                } else {
                    self.line(&[(3., 3.), (19., 19.)]);
                    self.arc(11., 5., 3., 192., 168.);
                    self.line(&[(14., 5.), (14., 10.5)]);
                    self.arc(11., 11., 3., 93., 116.);
                    self.arc(11., 10.5, 6.5, 0., 22.);
                    self.arc(11., 10.5, 6.5, 65., 115.);
                }
                self.line(&[(11., 17.), (11., 20.)]);
                self.line(&[(7.7, 20.), (14.3, 20.)]);
            }
            PLAY => {
                let points = [
                    PointF { X: 5.5, Y: 3.5 },
                    PointF { X: 18.5, Y: 11. },
                    PointF { X: 5.5, Y: 18.5 },
                ];
                self.color(ink);
                GdipFillPolygon(
                    self.dc,
                    self.fill.cast(),
                    points.as_ptr(),
                    3,
                    FillModeWinding,
                );
            }
            COPY => {
                self.rect(3., 7., 11.5, 13., 2., None);
                self.line(&[(7., 4.5), (7., 2.), (18.5, 2.), (18.5, 15.), (17., 15.)]);
            }
            REVEAL => {
                self.line(&[
                    (2., 18.),
                    (2., 4.),
                    (8., 4.),
                    (10., 6.),
                    (20., 6.),
                    (20., 18.),
                    (2., 18.),
                ]);
                self.line(&[(2., 9.), (20., 9.)]);
            }
            DISMISS => {
                self.line(&[(6., 6.), (16., 16.)]);
                self.line(&[(16., 6.), (6., 16.)]);
            }
            _ => {}
        }
    }
}

unsafe fn clear(dc: HDC, area: &RECT, color: u32) {
    SetDCBrushColor(dc, bgr(color));
    FillRect(dc, area, GetStockObject(DC_BRUSH));
}
pub unsafe fn surface(hwnd: HWND, dc: HDC) {
    let colors = COLORS.get();
    let mut r = RECT::default();
    GetClientRect(hwnd, &mut r);
    clear(dc, &r, colors.surface);
    if !panel::is_bar(hwnd) {
        let scale = GetDpiForWindow(hwnd) as f32 / 96.;
        let px = |n: i32| (n as f32 * scale).round() as i32;
        let y = r.bottom - px(64);
        for x in [51, 331, 422] {
            clear(
                dc,
                &RECT {
                    left: px(x),
                    right: px(x) + px(1),
                    top: y + px(20),
                    bottom: y + px(45),
                },
                colors.line,
            );
        }
        if y > 0 {
            clear(
                dc,
                &RECT {
                    left: px(18),
                    right: r.right - px(18),
                    top: y - px(1),
                    bottom: y,
                },
                colors.line,
            );
        }
    }
}

pub unsafe fn draw(d: &DRAWITEMSTRUCT) {
    let button = d.hwndItem;
    let id = d.CtlID as usize;
    let flags = GetWindowLongPtrW(button, GWLP_USERDATA);
    let checked = flags & 1 != 0;
    let hover = flags & 2 != 0;
    let down = d.itemState & ODS_SELECTED != 0;
    let disabled = IsWindowEnabled(button) == 0;
    let bar = panel::is_bar(GetParent(button));
    let colors = COLORS.get();
    let mut title = [0u16; 512];
    let len = GetWindowTextW(button, title.as_mut_ptr(), title.len() as i32);
    let dc = d.hDC;
    let mut r = d.rcItem;
    let scale = GetDpiForWindow(button) as f32 / 96.;
    let px = |n: f32| (n * scale).round() as i32;
    let w = r.right as f32 / scale;
    let h = r.bottom as f32 / scale;
    let ink = if id == RECORD {
        colors.surface
    } else if disabled || id == HIDE || (!checked && matches!(id, SYSTEM | MIC)) {
        colors.muted
    } else {
        colors.text
    };
    let font = SelectObject(dc, SendMessageW(button, WM_GETFONT, 0, 0) as HGDIOBJ);
    let mut extent = SIZE::default();
    GetTextExtentPoint32W(dc, title.as_ptr(), len, &mut extent);
    let mut align = DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX;
    clear(dc, &r, colors.surface);
    let p = Pen::new(dc, scale, ink);
    let metadata = if id == STATUS && !bar {
        title[..len as usize]
            .iter()
            .position(|v| *v == b'\n' as u16)
    } else {
        None
    };
    let label = match id {
        RECORD if bar => {
            p.dot(w / 2., h / 2., 15., RED);
            p.rect(w / 2. - 5.5, h / 2. - 5.5, 11., 11., 2.8, Some(0xffffff));
            false
        }
        RECORD => {
            let fill = if disabled || down {
                colors.muted
            } else if hover {
                if colors.text == LIGHT.text {
                    0x39393b
                } else {
                    0xe2e2e4
                }
            } else {
                colors.text
            };
            p.rect(0., 0., w, h, h / 2., Some(fill));
            let x = (w - extent.cx as f32 / scale - 20.) / 2.;
            if title[..len as usize]
                .iter()
                .copied()
                .eq("Stop".encode_utf16())
            {
                p.rect(x, h / 2. - 6., 12., 12., 2.8, Some(RED));
            } else {
                p.dot(x + 6., h / 2., 6.5, RED);
            }
            r.left = px(x + 20.);
            true
        }
        STATUS if metadata.is_some() => {
            let y = h / 2.;
            p.dot(12., y, 10., 0x32bf65);
            GdipSetPenColor(p.pen, 0xff0e331a);
            GdipSetPenWidth(p.pen, 2.);
            p.line(&[(7.5, y), (10.5, y + 3.), (16.5, y - 3.5)]);
            r.left = px(33.);
            false
        }
        STATUS => {
            if bar {
                p.dot(9., h / 2., 5., RED);
                r.left = px(22.);
            } else {
                align = DT_WORDBREAK | DT_NOPREFIX | DT_END_ELLIPSIS;
                let mut measure = r;
                DrawTextW(dc, title.as_ptr(), len, &mut measure, align | DT_CALCRECT);
                r.top = ((r.bottom - measure.bottom) / 2).max(0);
            }
            true
        }
        _ => {
            if checked || down || (hover && !disabled) {
                let fill = if checked || down {
                    colors.selected
                } else {
                    colors.hover
                };
                p.rect(0., 0., w, h, 12., Some(fill));
            }
            if matches!(id, MENU | SOURCE) {
                let text_width = (extent.cx as f32 / scale).min(w - 28.);
                let x = (w - text_width - 15.) / 2.;
                r.left = px(x);
                r.right = px(x + text_width + 1.);
                let arrow = x + text_width + 7.;
                p.line(&[
                    (arrow, h / 2. - 1.5),
                    (arrow + 4., h / 2. + 2.5),
                    (arrow + 8., h / 2. - 1.5),
                ]);
                true
            } else {
                p.translate(w / 2. - 11., h / 2. - 11.);
                p.icon(id, checked, ink, colors);
                false
            }
        }
    };
    drop(p);
    if let Some(split) = metadata {
        SetBkMode(dc, TRANSPARENT as i32);
        let mut detail = r;
        detail.top = px(22.);
        SetTextColor(dc, bgr(colors.muted));
        DrawTextW(
            dc,
            title[split + 1..].as_ptr(),
            len - split as i32 - 1,
            &mut detail,
            align,
        );
        let primary = GetDlgItem(GetParent(button), RECORD as i32);
        SelectObject(dc, SendMessageW(primary, WM_GETFONT, 0, 0) as HGDIOBJ);
        r.top = px(1.);
        r.bottom = px(24.);
        SetTextColor(dc, bgr(colors.text));
        DrawTextW(dc, title.as_ptr(), split as i32, &mut r, align);
    } else if label {
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, bgr(ink));
        DrawTextW(dc, title.as_ptr(), len, &mut r, align);
    }
    if d.itemState & ODS_FOCUS != 0 && !bar {
        let mut focus = d.rcItem;
        InflateRect(&mut focus, -px(3.), -px(3.));
        DrawFocusRect(dc, &focus);
    }
    SelectObject(dc, font);
}
