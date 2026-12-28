//! The same seven integer settings as the macOS app. Never store audio opt-ins,
//! window handles, display identifiers, portal handles or clip paths.
use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::Path,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Preferences {
    pub width: u32,
    pub fps: u32,
    pub max_mb: u32,
    pub cursor: bool,
    pub auto_copy: bool,
    pub hold: bool,
    pub capsule: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            width: 1920,
            fps: 30,
            max_mb: 0,
            cursor: true,
            auto_copy: true,
            hold: false,
            capsule: true,
        }
    }
}

impl Preferences {
    pub fn from_values([width, fps, max_mb, cursor, auto_copy, hold, capsule]: [u32; 7]) -> Self {
        Self {
            width: match width {
                1280 | 1920 | 2560 | 3840 => width,
                _ => 1920,
            },
            fps: if fps == 60 { 60 } else { 30 },
            max_mb: match max_mb {
                5 | 10 | 25 | 50 => max_mb,
                _ => 0,
            },
            cursor: cursor != 0,
            auto_copy: auto_copy != 0,
            hold: hold == 1,
            capsule: capsule != 0,
        }
    }

    pub fn values(&self) -> [u32; 7] {
        [
            self.width,
            self.fps,
            self.max_mb,
            self.cursor as u32,
            self.auto_copy as u32,
            self.hold as u32,
            self.capsule as u32,
        ]
    }

    const KEYS: [&'static str; 7] = [
        "width", "fps", "maxMB", "cursor", "autoCopy", "hold", "capsule",
    ];

    pub fn load(folder: &Path) -> Self {
        let path = folder.join("RustReel.json");
        if !fs::symlink_metadata(&path).is_ok_and(|m| m.is_file() && m.len() <= 4096) {
            return Self::default();
        }
        let Ok(raw) = fs::read_to_string(path) else {
            return Self::default();
        };
        // Only accept a flat dictionary of integer fields, including Swift's encoding.
        let Some(fields) = raw
            .trim()
            .strip_prefix('{')
            .and_then(|v| v.strip_suffix('}'))
        else {
            return Self::default();
        };
        let mut values = Self::default().values();
        for field in fields.split(',') {
            let Some((key, value)) = field.split_once(':') else {
                return Self::default();
            };
            let Some(name) = key
                .trim()
                .strip_prefix('"')
                .and_then(|v| v.strip_suffix('"'))
            else {
                return Self::default();
            };
            if let Some(i) = Self::KEYS.iter().position(|&s| s == name) {
                if let Ok(v) = value.trim().parse::<u32>() {
                    values[i] = v;
                }
            }
        }
        Self::from_values(values)
    }

    pub fn save(&self, folder: &Path) -> io::Result<()> {
        let fields = Self::KEYS
            .into_iter()
            .zip(self.values())
            .map(|(key, value)| format!("\"{key}\":{value}"))
            .collect::<Vec<_>>()
            .join(",");
        // Avoid an extra flush and rename on removable media when nothing
        // changed. Compare the canonical bytes so stale fields are still removed.
        let path = folder.join("RustReel.json");
        let bytes = format!("{{{fields}}}\n");
        if fs::symlink_metadata(&path).is_ok_and(|m| m.is_file() && m.len() == bytes.len() as u64)
            && fs::read(&path).is_ok_and(|existing| existing == bytes.as_bytes())
        {
            return Ok(());
        }
        let temp = folder.join(format!(".RustReel-{}.tmp", std::process::id()));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        let result = (|| {
            file.write_all(bytes.as_bytes())?;
            file.sync_all()?;
            drop(file);
            fs::rename(&temp, path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(temp);
        }
        result
    }
}
