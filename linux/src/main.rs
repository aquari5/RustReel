//! Rust owns paths and session transitions. The GTK adapter owns the portal
//! and GStreamer objects on a GLib main loop. Communication is over anonymous pipes.
use rustreel::Session;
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
fn run(root: PathBuf) -> io::Result<()> {
    let mut child = Command::new("python3")
        .args([
            "-I",
            "-B",
            "-u",
            "-c",
            include_str!("../desktop.py"),
            &path(&root)?,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut session = Session::new(root);
    let mut input = child.stdin.take().unwrap();
    let output = BufReader::new(child.stdout.take().unwrap());
    for line in output.lines() {
        let line = line?;
        let reply = match handle(&mut session, &line) {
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
    run(root)
}
#[cfg(test)]
mod tests {
    use super::*;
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
