//! Rust owns paths and session transitions. The GTK adapter owns the portal
//! and GStreamer objects on a GLib main loop. Communication is over anonymous pipes.
use rustreel::{dimensions, Phase, Preferences, Session, SharePlan};
use std::{
    io::{self, BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
fn path(p: &Path) -> io::Result<String> {
    p.to_str()
        .filter(|s| !s.contains(['\n', '\r']))
        .map(str::to_owned)
        .ok_or_else(|| io::Error::other("Use a single-line UTF-8 path."))
}
fn handle(s: &mut Session, line: &str) -> io::Result<String> {
    match line {
        "START" if s.started() => Ok(String::new()),
        "STOP" if s.stop() => Ok(String::new()),
        "FINISH" => path(s.finish()?),
        "ABORT" => {
            s.abort();
            Ok(String::new())
        }
        _ if line.starts_with("BEGIN ") => path(s.begin(&line[6..])?),
        _ => Err(io::Error::other("Unexpected recording state")),
    }
}
fn numbers<const N: usize>(text: &str) -> io::Result<[u32; N]> {
    text.split_whitespace()
        .map(str::parse::<u32>)
        .collect::<Result<Vec<_>, _>>()
        .ok()
        .and_then(|values| values.try_into().ok())
        .ok_or_else(|| io::Error::other("Invalid settings"))
}

fn request(
    s: &mut Session,
    folder: &Path,
    share: &mut Option<SharePlan>,
    line: &str,
) -> io::Result<String> {
    let (cmd, args) = line.split_once(' ').unwrap_or((line, ""));
    let idle = s.phase == Phase::Idle;
    match cmd {
        "INFO" if idle => {
            let file = if let Some(p) = share.as_ref() {
                &p.pending
            } else {
                s.path()
            };
            let movie = rustreel::inspect_movie(file)?;
            Ok(format!("{} {}", movie.millis, movie.audio as u8))
        }
        "OPTIONS" => Ok(Preferences::load(folder)
            .values()
            .map(|n| n.to_string())
            .join(" ")),
        "SAVE" if idle => {
            Preferences::from_values(numbers(args)?).save(folder)?;
            Ok(String::new())
        }
        "SIZE" => {
            let [w, h, limit] = numbers(args)?;
            let (w, h) = dimensions(w, h, limit);
            Ok(format!("{w} {h}"))
        }
        "PLAN"
            if idle
                && s.path().file_stem() == s.path().parent().and_then(Path::file_name)
                && !s.path().as_os_str().is_empty() =>
        {
            let [mb, ms, w, h, audio, pass] = numbers(args)?;
            *share = None;
            *share = SharePlan::new(s.path(), mb, ms as u64, (w, h), audio, pass)?;
            if let Some(p) = share {
                Ok(format!(
                    "{} {} {} {}",
                    p.width,
                    p.height,
                    p.bitrate,
                    path(&p.pending)?
                ))
            } else {
                Ok(String::new())
            }
        }
        "PUBLISH" if idle => {
            let [ms] = numbers(args)?;
            let p = share
                .take()
                .ok_or_else(|| io::Error::other("No pending share copy"))?;
            match p.publish(ms as u64)? {
                Some(file) => path(&file),
                None => Ok(String::new()),
            }
        }
        _ => {
            if matches!(cmd, "ABORT" | "BEGIN") {
                *share = None;
            }
            handle(s, line)
        }
    }
}

const ADAPTER: &str = concat!(
    include_str!("../media.py"),
    "\n",
    include_str!("../shortcuts.py"),
    "\n",
    include_str!("../panel.py"),
    "\n",
    include_str!("../desktop.py"),
);

fn run(root: PathBuf, program: &str) -> io::Result<()> {
    let mut adapter = Command::new("python3");
    // Prevent per-thread glibc arenas from retaining a full set of frame buffers
    // after each clip on high-core-count desktops. Respect explicit overrides.
    if std::env::var_os("MALLOC_ARENA_MAX").is_none() {
        adapter.env("MALLOC_ARENA_MAX", "4");
    }
    let mut child = adapter
        .args(["-I", "-B", "-u", "-c", program, &path(&root)?])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let folder = root.parent().unwrap().to_owned();
    let mut share = None;
    let mut session = Session::new(root);
    let mut input = child.stdin.take().unwrap();
    let output = BufReader::new(child.stdout.take().unwrap());
    for line in output.lines() {
        let line = line?;
        let reply = match request(&mut session, &folder, &mut share, &line) {
            Ok(msg) => format!("OK {msg}"),
            Err(e) => format!("ERR {e}"),
        };
        writeln!(input, "{reply}")?;
        input.flush()?;
    }
    session.abort();
    if child.wait()?.success() {
        Ok(())
    } else {
        Err(io::Error::other(
            "Check the GTK, PipeWire and GStreamer requirements in README.md.",
        ))
    }
}
fn main() -> io::Result<()> {
    let root = std::env::current_exe()?
        .parent()
        .unwrap()
        .join("Recordings");
    run(root, ADAPTER)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "Uses a disposable desktop with synthetic video and audio"]
    fn desktop() -> io::Result<()> {
        if std::env::var("RUSTREEL_TEST_DESKTOP").as_deref() != Ok("1") {
            return Err(io::Error::other(
                "Run scripts/test-linux-desktop.sh in a disposable session.",
            ));
        }
        let root = std::env::current_dir()?.join(".local/desktop-tests/Linux/Recordings");
        std::fs::create_dir_all(&root)?;
        let test = format!(
            "__name__='rustreel_test'\n{ADAPTER}\n{}",
            include_str!("../../tests/linux_desktop.py")
        );
        run(root, &test)
    }
    #[test]
    fn protocol() {
        let mut s = Session::new(
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.local/tests/protocol"),
        );
        assert!(handle(&mut s, "BEGIN ../../foo").is_err());
        assert!(handle(&mut s, "START").is_err());
        let p = handle(&mut s, "BEGIN 222").unwrap();
        assert!(p.ends_with(".partial.mp4"));
        assert!(handle(&mut s, "START").is_ok());
        assert!(handle(&mut s, "STOP").is_ok());
        assert!(handle(&mut s, "FINISH").is_err());
        handle(&mut s, "ABORT").unwrap();
    }
}
