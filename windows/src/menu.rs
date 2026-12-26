//! Native menus for the selected source and infrequently changed preferences.
use super::*;

pub const WIDTH: usize = 100;
pub const RATE: usize = 110;
pub const LIMIT: usize = 120;

unsafe fn add(popup: HMENU, id: usize, title: &str, checked: bool) {
    AppendMenuW(
        popup,
        MF_STRING | if checked { MF_CHECKED } else { 0 },
        id,
        wide(title).as_ptr(),
    );
}
unsafe fn sep(popup: HMENU) {
    AppendMenuW(popup, MF_SEPARATOR, 0, null_mut());
}
unsafe fn select(h: HWND, popup: HMENU, id: usize) -> usize {
    let mut pt = POINT::default();
    let mut align = TPM_RIGHTBUTTON | TPM_RETURNCMD;
    if id == 0 {
        GetCursorPos(&mut pt);
    } else {
        let mut r = RECT::default();
        GetWindowRect(GetDlgItem(h, id as i32), &mut r);
        pt.x = (r.left + r.right) / 2;
        pt.y = r.top - 8;
        align |= TPM_BOTTOMALIGN | TPM_CENTERALIGN;
    }
    SetForegroundWindow(h);
    let command = TrackPopupMenu(popup, align, pt.x, pt.y, 0, h, null_mut());
    PostMessageW(h, WM_NULL, 0, 0);
    DestroyMenu(popup);
    command as usize
}
unsafe fn submenu(parent: HMENU, id: usize, label: &str, items: &[&str], current: usize) {
    let sub = CreatePopupMenu();
    for (i, s) in items.iter().enumerate() {
        add(sub, id + i, s, i == current);
    }
    let title = format!("{label}\t{}", items[current]);
    AppendMenuW(parent, MF_POPUP, sub as usize, wide(&title).as_ptr());
}

pub unsafe fn options(h: HWND, p: Preferences, tray: bool, busy: bool) -> usize {
    let popup = CreatePopupMenu();
    if popup.is_null() {
        return 0;
    }
    if tray {
        add(
            popup,
            RECORD,
            if busy { "Stop recording" } else { "Record" },
            false,
        );
    } else {
        submenu(
            popup,
            WIDTH,
            "Resolution",
            &["720p", "1080p", "1440p", "4K"],
            WIDTHS.iter().position(|v| *v == p.width).unwrap_or(1),
        );
        submenu(
            popup,
            RATE,
            "Frame rate",
            &["30 fps", "60 fps"],
            usize::from(p.fps == 60),
        );
        submenu(
            popup,
            LIMIT,
            "File size limit",
            &["No limit", "5 MB", "10 MB", "25 MB", "50 MB"],
            LIMITS
                .iter()
                .position(|v| *v == p.max_mb)
                .unwrap_or_default(),
        );
        sep(popup);
        add(popup, CURSOR, "&Show cursor", p.cursor);
        add(popup, FLOAT, "Floating timer", p.capsule);
        add(popup, AUTO, "Copy after recording", p.auto_copy);
        add(popup, HOLD, "Hold Ctrl + Shift + R to record", p.hold);
    }
    sep(popup);
    add(popup, FOLDER, "Open recordings", false);
    add(popup, QUIT, "Quit RustReel", false);
    select(h, popup, if tray { 0 } else { MENU })
}

struct Entry {
    name: String,
    source: Source,
}
fn available(mode: usize) -> Vec<Entry> {
    if mode == WINDOW {
        return Window::enumerate()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|w| {
                if w.process_id().ok() == Some(std::process::id()) || !w.is_valid() {
                    return None;
                }
                let name = w.title().ok()?;
                if name.trim().is_empty() {
                    return None;
                }
                Some(Entry {
                    name: name.chars().take(110).collect(),
                    source: Source::Window(w),
                })
            })
            .collect();
    }
    let mut displays = Monitor::enumerate().unwrap_or_default();
    let main = Monitor::primary().ok();
    displays.sort_by_key(|m| Some(*m) != main);
    displays
        .into_iter()
        .enumerate()
        .map(|(i, d)| {
            let label = if Some(d) == main {
                "Main display".into()
            } else {
                format!("Display {}", i + 1)
            };
            Entry {
                name: format!(
                    "{label}   ·   {} × {}",
                    d.width().unwrap_or(0),
                    d.height().unwrap_or(0)
                ),
                source: Source::Display(d, None),
            }
        })
        .collect()
}

pub struct Picker {
    pub mode: usize,
    current: Option<Entry>,
    pub region: Option<Region>,
}
impl Picker {
    pub unsafe fn new(h: HWND) -> Self {
        let mut state = Self {
            mode: DISPLAY,
            current: None,
            region: None,
        };
        state.change(h, DISPLAY);
        state
    }

    pub unsafe fn change(&mut self, h: HWND, mode: usize) {
        self.mode = mode;
        self.region = None;
        self.current = available(mode).into_iter().next();
        for id in DISPLAY..=REGION {
            mark(h, id, id == mode);
        }
        self.update(h);
    }

    pub unsafe fn update(&self, h: HWND) {
        let label = match &self.current {
            None => "Refresh".to_string(),
            Some(_) if self.mode == REGION => self
                .region
                .map(|r| format!("{} × {}", r.width, r.height))
                .unwrap_or_else(|| "Select area…".into()),
            Some(e) if self.mode == DISPLAY => {
                e.name.split("   ·   ").next().unwrap_or("Display").into()
            }
            Some(e) => e.name.clone(),
        };
        text(h, SOURCE, &label);
        text(
            h,
            STATUS,
            if self.current.is_none() {
                "No sources found. Click Refresh to try again."
            } else {
                ""
            },
        );
        enabled(h, RECORD, self.current.is_some());
    }

    pub fn source(&self) -> Option<Source> {
        self.current.as_ref().map(|e| e.source)
    }

    pub unsafe fn choose(&mut self, h: HWND) -> bool {
        let entries = available(self.mode);
        if entries.is_empty() {
            self.change(h, self.mode);
            return false;
        }
        let index = if self.mode == REGION && entries.len() == 1 {
            0
        } else {
            let popup = CreatePopupMenu();
            if popup.is_null() {
                return false;
            }
            for (i, item) in entries.iter().enumerate() {
                let active = match (self.source(), item.source) {
                    (Some(Source::Display(a, _)), Source::Display(b, _)) => a == b,
                    (Some(Source::Window(a)), Source::Window(b)) => a == b,
                    _ => false,
                };
                add(popup, i + 1, &item.name.replace('&', "&&"), active);
            }
            let command = select(h, popup, SOURCE);
            if command == 0 {
                return false;
            }
            command - 1
        };
        self.current = entries.into_iter().nth(index);
        self.region = None;
        self.update(h);
        self.mode == REGION && self.current.is_some()
    }
}
