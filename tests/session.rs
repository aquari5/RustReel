use rustreel::*;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
static ID: AtomicU64 = AtomicU64::new(0);
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join(".local/tests")
            .join(format!(
                "case-{}-{}",
                std::process::id(),
                ID.fetch_add(1, Ordering::Relaxed)
            ));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
    fn session(&self) -> Session {
        Session::new(self.0.clone())
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
const SHORT: &[u8] = b"\x00\x00\x00\x0cftypisom\x00\x00\x00\x0cmoov1234\x00\x00\x00\x0cmdat1234";
#[test]
fn transactions() {
    let f = Fixture::new();
    let mut s = f.session();
    assert!(!s.started());
    assert!(!s.stop());
    assert!(s.finish().is_err());
    let partial = s.begin("2026-01-03_12-20").unwrap().to_owned();
    assert!(s.begin("2").is_err());
    assert!(s.started());
    assert!(!s.started());
    assert!(s.finish().is_err());
    fs::write(&partial, SHORT).unwrap();
    assert!(s.stop());
    assert!(!s.stop());
    let out = s.finish().unwrap().to_owned();
    assert!(!partial.exists());
    assert!(out.ends_with("RustReel-2026-01-03_12-20.mp4"));
    assert_eq!(fs::read(out).unwrap(), SHORT);
    assert_eq!(s.phase, Phase::Idle);
}
#[test]
fn repeated_names_never_collide() {
    let f = Fixture::new();
    let mut a = f.session();
    let mut b = f.session();
    assert_ne!(a.begin("1").unwrap(), b.begin("1").unwrap());
    a.abort();
    b.abort();
    assert!(fs::read_dir(f.0.clone()).unwrap().next().is_none());
}
#[test]
fn interrupted_media_survives() {
    let f = Fixture::new();
    let mut s = f.session();
    let p = s.begin("2").unwrap().to_owned();
    fs::write(&p, &SHORT[..30]).unwrap();
    s.started();
    s.stop();
    assert!(s.finish().is_err());
    s.abort();
    assert!(p.exists());
    assert_eq!(s.phase, Phase::Idle);
}
#[test]
fn reject_bad_names() {
    let f = Fixture::new();
    for name in ["", "../1", "1/2", "a.mp4", "2\0", "..", "hello", "_test"] {
        assert!(f.session().begin(name).is_err());
    }
}
#[test]
fn verify_box_bounds() {
    let f = Fixture::new();
    let p = f.0.join("sample.mp4");
    for i in 0..SHORT.len() {
        fs::write(&p, &SHORT[..i]).unwrap();
        assert!(check_mp4(&p).is_err());
    }
    let mut ext = SHORT[..24].to_vec();
    ext.extend(b"\0\0\0\x01mdat\0\0\0\0\0\0\0\x14data");
    fs::write(&p, &ext).unwrap();
    check_mp4(&p).unwrap();
    ext[32..40].fill(255);
    fs::write(&p, ext).unwrap();
    assert!(check_mp4(&p).is_err());
}
#[test]
fn even_fit() {
    assert_eq!(dimensions(4608, 2592, 1920), (1920, 1080));
    assert_eq!(dimensions(1081, 1921, 1920), (1080, 1920));
    assert_eq!(dimensions(641, 481, 3840), (640, 480));
    assert_eq!(dimensions(1, 9999, 1920), (2, 1920));
}
#[test]
fn never_replace_existing_clip() {
    let f = Fixture::new();
    let mut s = f.session();
    let p = s.begin("3").unwrap().to_owned();
    let out = p.parent().unwrap().join("RustReel-3.mp4");
    fs::write(&out, b"existing").unwrap();
    fs::write(&p, SHORT).unwrap();
    s.started();
    s.stop();
    assert!(s.finish().is_err());
    assert_eq!(fs::read(&out).unwrap(), b"existing");
}
#[test]
fn real_media_when_provided() {
    if let Some(path) = std::env::var_os("RUSTREEL_TEST_MP4") {
        let f = Fixture::new();
        let mut s = f.session();
        let p = s.begin("42").unwrap();
        fs::copy(path, p).unwrap();
        assert!(s.started());
        assert!(s.stop());
        assert!(s.finish().unwrap().exists());
    }
}
#[test]
fn reasonable_budgets() {
    let budget = video_budget(10_000_000, 60_000, 128_000, 0).unwrap();
    assert!((1_000_000..1_120_000).contains(&budget));
    assert!(video_budget(10_000_000, 60_000, 128_000, 1).unwrap() < budget);
    assert_eq!(video_budget(5_000_000, 3_600_000, 128_000, 0), None);
    assert_eq!(video_budget(5_000_000, 0, 0, 0), None);
    assert_eq!(video_budget(5_000_000, 1, 0, 0), Some(60_000_000));
}
