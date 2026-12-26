//! Inspect finalized recorder output using movie headers, without decoding frames.
//! All offsets are bounded by the containing box. No allocation depends on a box size.
use super::{check_mp4, invalid};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

#[derive(Debug, PartialEq, Eq)]
pub struct Movie {
    pub millis: u64,
    pub audio: bool,
}
fn children(
    mut file: &File,
    start: u64,
    end: u64,
    mut visit: impl FnMut([u8; 4], u64, u64) -> io::Result<()>,
) -> io::Result<()> {
    let mut pos = start;
    let mut count = 0;
    while end - pos >= 8 {
        count += 1;
        if count > 65536 {
            return Err(invalid("Invalid MP4 header"));
        }
        file.seek(SeekFrom::Start(pos))?;
        let mut h = [0; 8];
        file.read_exact(&mut h)?;
        let (size, header) = match u32::from_be_bytes(h[..4].try_into().unwrap()) {
            0 => (end - pos, 8),
            1 => {
                let mut big = [0; 8];
                file.read_exact(&mut big)?;
                (u64::from_be_bytes(big), 16)
            }
            n => (n as u64, 8),
        };
        if size < header || size > end - pos {
            return Err(invalid("Invalid movie box"));
        }
        visit(h[4..].try_into().unwrap(), pos + header, pos + size)?;
        pos += size;
    }
    if pos != end {
        return Err(invalid("Truncated movie box"));
    }
    Ok(())
}

fn duration(mut f: &File, a: u64, b: u64) -> io::Result<u64> {
    if b - a < 20 {
        return Err(invalid("Missing movie header"));
    }
    f.seek(SeekFrom::Start(a))?;
    let mut h = [0; 32];
    f.read_exact(&mut h[..20])?;
    let (offset, ticks) = match h[0] {
        0 => (12, u32::from_be_bytes(h[16..20].try_into().unwrap()) as u64),
        1 if b - a >= 32 => {
            f.read_exact(&mut h[20..])?;
            (20, u64::from_be_bytes(h[24..32].try_into().unwrap()))
        }
        _ => return Err(invalid("Unsupported movie header")),
    };
    let scale = u32::from_be_bytes(h[offset..offset + 4].try_into().unwrap()) as u64;
    ticks
        .checked_mul(1000)
        .and_then(|n| n.checked_div(scale))
        .filter(|ms| *ms > 0)
        .ok_or_else(|| invalid("Invalid recording duration"))
}

pub fn inspect_movie(path: &Path) -> io::Result<Movie> {
    check_mp4(path)?;
    let f = File::open(path)?;
    let (mut video, mut audio, mut millis) = (0, 0, 0);
    children(&f, 0, f.metadata()?.len(), |kind, a, b| {
        if &kind != b"moov" {
            return Ok(());
        }
        children(&f, a, b, |kind, a, b| {
            if &kind == b"mvhd" {
                millis = duration(&f, a, b)?
            }
            if &kind != b"trak" {
                return Ok(());
            }
            children(&f, a, b, |kind, a, b| {
                if &kind != b"mdia" {
                    return Ok(());
                }
                children(&f, a, b, |kind, a, b| {
                    if &kind == b"hdlr" && b - a >= 12 {
                        let mut tag = [0; 4];
                        let mut reader = &f;
                        reader.seek(SeekFrom::Start(a + 8))?;
                        reader.read_exact(&mut tag)?;
                        match &tag {
                            b"vide" => video += 1,
                            b"soun" => audio += 1,
                            _ => (),
                        }
                    }
                    Ok(())
                })
            })
        })
    })?;
    if video != 1 || audio > 1 || millis == 0 {
        return Err(invalid("Missing video or unexpected MP4 tracks"));
    }
    Ok(Movie {
        millis,
        audio: audio == 1,
    })
}
