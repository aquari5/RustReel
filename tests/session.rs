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

#[test]
fn mac_preferences_round_trip_without_audio() {
    let f = Fixture::new();
    let file = f.0.join("RustReel.json");
    fs::write(&file,r#"{ "fps":60, "width":3840, "maxMB":10, "mic":1, "audio":1, "autoCopy":0, "hold":1, "capsule":0, "cursor":0 }"#).unwrap();
    let p = Preferences::load(&f.0);
    assert_eq!(p.values(), [3840, 60, 10, 0, 0, 1, 0]);
    p.save(&f.0).unwrap();
    assert_eq!(Preferences::load(&f.0), p);
    let s = fs::read_to_string(&file).unwrap();
    assert!(!s.contains("mic") && !s.contains("audio"));
    Preferences::default().save(&f.0).unwrap();
    assert_eq!(Preferences::load(&f.0), Preferences::default());
}
#[test]
fn saving_identical_preferences_does_not_replace_the_file() {
    let f = Fixture::new();
    let mut prefs = Preferences::default();
    prefs.save(&f.0).unwrap();
    // A second write would have to reserve this temporary name again.
    let temp = f.0.join(format!(".RustReel-{}.tmp", std::process::id()));
    fs::write(&temp, b"busy").unwrap();
    prefs.save(&f.0).unwrap();
    prefs.hold = true;
    assert!(prefs.save(&f.0).is_err());
    assert_eq!(fs::read(&temp).unwrap(), b"busy");
    fs::remove_file(temp).unwrap();
    prefs.save(&f.0).unwrap();
    assert_eq!(Preferences::load(&f.0), prefs);
}
#[test]
fn invalid_options_have_safe_defaults() {
    let f = Fixture::new();
    for raw in [
        "bad",
        r#"{"fps":999,"width":0,"maxMB":99,"hold":4}"#,
        r#"{"fps":60,"bad":{}}"#,
    ] {
        fs::write(f.0.join("RustReel.json"), raw).unwrap();
        let p = Preferences::load(&f.0);
        assert!(p.fps == 30 || p.fps == 60);
        assert_eq!((p.width, p.max_mb, p.hold), (1920, 0, false));
    }
}
#[test]
fn smaller_copy_requires_complete_verified_mp4() {
    let f = Fixture::new();
    let source = f.0.join("orig.mp4");
    fs::write(&source, SHORT).unwrap();
    let plan = |pass| SharePlan::new(&source, 5, 12000, (3840, 2160), 128000, pass);
    assert!(plan(0).unwrap().is_none());
    fs::OpenOptions::new()
        .write(true)
        .open(&source)
        .unwrap()
        .set_len(5_000_001)
        .unwrap();
    let p = plan(0).unwrap().unwrap();
    assert_eq!((p.width, p.height), (1920, 1080));
    fs::write(&p.pending, b"incomplete").unwrap();
    assert!(p.publish(12000).is_err());
    fs::write(&p.pending, SHORT).unwrap();
    assert!(p.publish(11500).is_err());
    let saved = p.publish(12010).unwrap().unwrap();
    assert_eq!(saved, f.0.join("orig.share.mp4"));
    assert!(plan(1).is_err());
    drop(p);
    assert_eq!(source.metadata().unwrap().len(), 5_000_001);
    assert_eq!(fs::read(saved).unwrap(), SHORT);
}
#[test]
fn over_budget_export_retries_and_cleans_up() {
    let f = Fixture::new();
    let source = f.0.join("src.mp4");
    let mut raw = SHORT.to_owned();
    raw[24..28].fill(0); // Last box runs to EOF
    raw.resize(5_000_001, 0);
    fs::write(&source, raw).unwrap();
    let plan = |ms, pass| SharePlan::new(&source, 5, ms, (800, 1200), 128000, pass);
    let p = plan(20000, 0).unwrap().unwrap();
    fs::copy(&source, &p.pending).unwrap();
    assert_eq!(p.publish(20000).unwrap(), None);
    let pending = p.pending.clone();
    let rate = p.bitrate;
    drop(p);
    assert!(!pending.exists());
    assert!(plan(20000, 1).unwrap().unwrap().bitrate < rate);
    assert!(plan(1200000, 1).is_err());
    assert!(source.exists());
}
