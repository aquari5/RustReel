//! Size-limited exports are siblings of a finalized original. The encoder
//! writes only to the pending path. Callers must also verify track duration.
use crate::{check_mp4, dimensions, invalid, video_budget};
use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug)]
pub struct SharePlan {
    pub width: u32,
    pub height: u32,
    pub bitrate: u32,
    pub pending: PathBuf,
    destination: PathBuf,
    cap: u64,
    millis: u64,
}

impl SharePlan {
    pub fn new(
        original: &Path,
        max_mb: u32,
        millis: u64,
        size: (u32, u32),
        audio_bps: u32,
        pass: u32,
    ) -> io::Result<Option<Self>> {
        if max_mb == 0 {
            return Ok(None);
        }
        if !matches!(max_mb, 5 | 10 | 25 | 50) || size.0 < 2 || size.1 < 2 {
            return Err(invalid("Invalid share settings"));
        }
        let cap = u64::from(max_mb) * 1_000_000;
        if original.metadata()?.len() <= cap {
            return Ok(None);
        }
        let bitrate = video_budget(cap, millis, audio_bps, pass)
            .ok_or_else(|| invalid("Clip too long for the selected size."))?;
        let limit = match bitrate {
            0..350_000 => 640,
            350_000..900_000 => 960,
            900_000..2_100_000 => 1280,
            _ => 1920,
        };
        let (width, height) = dimensions(size.0, size.1, limit);
        let pending = original.with_extension(format!("share-{pass}.partial.mp4"));
        let destination = original.with_extension("share.mp4");
        for file in [&pending, &destination] {
            if file.try_exists()? || file.is_symlink() {
                return Err(invalid("Share copy already exists"));
            }
        }
        Ok(Some(Self {
            width,
            height,
            bitrate,
            pending,
            destination,
            cap,
            millis,
        }))
    }

    pub fn publish(&self, actual_ms: u64) -> io::Result<Option<PathBuf>> {
        if self.pending.is_symlink()
            || self.destination.try_exists()?
            || self.destination.is_symlink()
        {
            return Err(invalid("Unsafe destination for share copy"));
        }
        check_mp4(&self.pending)?;
        if actual_ms == 0 || self.millis.abs_diff(actual_ms) >= 150 {
            return Err(invalid("Incomplete share copy"));
        }
        if self.pending.metadata()?.len() > self.cap {
            return Ok(None);
        }
        std::fs::rename(&self.pending, &self.destination)?;
        Ok(Some(self.destination.clone()))
    }
}
impl Drop for SharePlan {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.pending);
    }
}
