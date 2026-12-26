//! RustReel's shared recorder state, file policies and portable MP4 validation.
mod movie;
pub use movie::{inspect_movie, Movie};
mod preferences;
mod share;
pub use preferences::Preferences;
pub use share::SharePlan;

use std::{
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::Instant,
};

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Idle = 0,
    Preparing = 1,
    Recording = 2,
    Finishing = 3,
}

#[derive(Debug)]
pub struct Session {
    root: PathBuf,
    pub phase: Phase,
    path: PathBuf,
    since: Option<Instant>,
}

fn invalid(s: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, s)
}

impl Session {
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            phase: Phase::Idle,
            path: PathBuf::new(),
            since: None,
        }
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn begin(&mut self, stamp: &str) -> io::Result<&Path> {
        if self.phase != Phase::Idle {
            return Err(invalid("Session in progress"));
        }
        if !(1..=48).contains(&stamp.len())
            || !stamp
                .bytes()
                .all(|c| c.is_ascii_digit() || c == b'-' || c == b'_')
        {
            return Err(invalid("Invalid timestamp"));
        }
        fs::create_dir_all(&self.root)?;
        if self.root.is_symlink() {
            return Err(invalid("Recording directory cannot be a symbolic link"));
        }
        // One private directory per clip makes reservation atomic, including on exFAT.
        for n in 0..1000 {
            let suffix = if n == 0 {
                String::new()
            } else {
                format!("-{n}")
            };
            let name = format!("RustReel-{stamp}{suffix}");
            let dir = self.root.join(&name);
            match fs::create_dir(&dir) {
                Ok(()) => {
                    self.path = dir.join(format!("{name}.partial.mp4"));
                    self.phase = Phase::Preparing;
                    return Ok(&self.path);
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        Err(invalid("Clip name exhausted"))
    }
    pub fn started(&mut self) -> bool {
        if self.phase != Phase::Preparing {
            return false;
        }
        self.since = Some(Instant::now());
        self.phase = Phase::Recording;
        true
    }
    pub fn elapsed(&self) -> u64 {
        self.since.map_or(0, |t| t.elapsed().as_secs())
    }
    pub fn stop(&mut self) -> bool {
        if self.phase != Phase::Recording {
            return false;
        }
        self.phase = Phase::Finishing;
        true
    }
    pub fn abort(&mut self) {
        if self.phase == Phase::Idle {
            return;
        }
        if let Some(dir) = self.path.parent() {
            let _ = fs::remove_dir(dir);
        }
        self.phase = Phase::Idle;
        self.since = None;
    }
    pub fn finish(&mut self) -> io::Result<&Path> {
        if self.phase != Phase::Finishing {
            return Err(invalid("Not finalizing"));
        }
        check_mp4(&self.path)?;
        let folder = self.path.parent().unwrap();
        let out = folder
            .join(folder.file_name().unwrap())
            .with_extension("mp4");
        if out.try_exists()? {
            return Err(invalid("Destination already exists"));
        }
        fs::rename(&self.path, &out)?;
        self.path = out;
        self.phase = Phase::Idle;
        self.since = None;
        Ok(&self.path)
    }
}

/// Fast structural check, not a decoder. Skip large media payloads without reading them.
pub fn check_mp4(path: &Path) -> io::Result<()> {
    let mut f = File::open(path)?;
    let len = f.metadata()?.len();
    let (mut pos, mut ftyp, mut moov, mut media) = (0u64, false, false, false);
    while pos < len {
        f.seek(SeekFrom::Start(pos))?;
        let mut h = [0; 8];
        f.read_exact(&mut h)?;
        let (size, header) = match u32::from_be_bytes(h[..4].try_into().unwrap()) {
            0 => (len - pos, 8),
            1 => {
                let mut b = [0; 8];
                f.read_exact(&mut b)?;
                (u64::from_be_bytes(b), 16)
            }
            v => (v as u64, 8),
        };
        if size < header || size > len - pos {
            return Err(invalid("Incomplete MP4 box"));
        }
        if size > header {
            match &h[4..] {
                b"ftyp" => ftyp = true,
                b"moov" => moov = true,
                b"mdat" => media = true,
                _ => (),
            }
        }
        pos += size;
    }
    if ftyp && moov && media {
        Ok(())
    } else {
        Err(invalid("Missing MP4 data"))
    }
}

/// Constrain the longest edge, use even chroma dimensions and never enlarge content.
pub fn dimensions(w: u32, h: u32, limit: u32) -> (u32, u32) {
    let long = w.max(h).max(1) as u64;
    let scaled = |x: u32| (((x as u64 * long.min(limit as u64) / long) as u32) & !1).max(2);
    (scaled(w), scaled(h))
}

#[cfg(target_os = "macos")]
mod apple;

/// Compute a conservative video budget in bit/s. Reserve 8% plus 16 KiB
/// for VBR variation and MP4 tables. Refuse unusable budgets, never truncate.
pub fn video_budget(cap_bytes: u64, millis: u64, audio_bps: u32, pass: u32) -> Option<u32> {
    if millis == 0 || pass > 1 {
        return None;
    }
    let bytes = cap_bytes.checked_sub(16 * 1024)? as u128;
    let pct = if pass == 0 { 92 } else { 68 };
    let gross = bytes * 8000 * pct / (100 * millis as u128);
    let net = gross.saturating_sub(audio_bps as u128);
    (net >= 120_000).then(|| net.min(60_000_000) as u32)
}
