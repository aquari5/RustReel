//! Only synthetic content. Opt in with the ignored tests on a disposable desktop.
use crate::{media, Error};
use rustreel::{inspect_movie, Preferences};
use std::path::PathBuf;
use std::time::Instant;

fn test_folder() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join(".local/desktop-tests");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn pattern(w: usize, h: usize) -> Vec<u8> {
    let mut image = vec![255u8; w * h * 4];
    let mut seed = 0x5b7a3d8cu32;
    for (i, pixel) in image.chunks_exact_mut(4).enumerate() {
        let y = i / w;
        if y < h / 6 {
            pixel[..3].copy_from_slice(&[0, 0, 255]);
        } else if y >= 5 * h / 6 {
            pixel[..3].copy_from_slice(&[255, 0, 0]);
        } else {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            pixel[..3].copy_from_slice(&seed.to_le_bytes()[1..]);
        }
    }
    image
}

fn tone(n: usize, hz: f64) -> i16 {
    ((n as f64 * std::f64::consts::TAU * hz / 48000.).sin() * 9000.) as i16
}

#[test]
#[ignore = "Requires Windows H.264 and AAC components"]
fn native_media() -> Result<(), Error> {
    let _runtime = media::Runtime::start()?;
    let dir = test_folder();
    for (w, h, fps, seconds, audio) in [(640, 360, 30, 2, false), (1920, 1080, 60, 5, true)] {
        let path = dir.join(format!("native-{h}.mp4"));
        let _ = std::fs::remove_file(path.with_extension("share.mp4"));
        let mut pixels = pattern(w as usize, h as usize);
        let size = (w, h);
        let t = Instant::now();
        let writer = media::Writer::new(&path, size, fps, audio)?;
        let setup = t.elapsed();
        let n = fps * seconds;
        for i in 0..n {
            let at = |k: u32| k as i64 * 10_000_000 / fps as i64;
            // Shift the center texture. The colored bands serve as orientation markers.
            let stride = w as usize * 4;
            pixels[h as usize / 6 * stride..(5 * h as usize / 6) * stride]
                .rotate_left(4 * ((i * 17 + 131) % w) as usize);
            writer.frame(&pixels, at(i), at(i + 1) - at(i))?;
            if audio {
                let first = i * 48000 / fps;
                let pcm: Vec<i16> = (first..first + 48000 / fps)
                    .flat_map(|k| [tone(k as usize, 440.), tone(k as usize, 880.)])
                    .collect();
                writer.pcm(&pcm, first as u64)?;
            }
        }
        let stop = Instant::now();
        writer.finish()?;
        let elapsed = t.elapsed();
        let info = inspect_movie(&path)?;
        println!("MEDIA size={w}x{h} fps={fps} audio={audio} frames={n} setup_ms={} elapsed_ms={} finish_ms={} bytes={} duration_ms={}",setup.as_millis(),elapsed.as_millis(),stop.elapsed().as_millis(),path.metadata()?.len(),info.millis);
        assert!(info.millis.abs_diff(seconds as u64 * 1000) < 150);
        assert_eq!(info.audio, audio);
        let original = path.metadata()?.len();
        let prefs = Preferences {
            max_mb: 5,
            fps,
            ..Default::default()
        };
        let t = Instant::now();
        let result = media::share(&path, size, prefs, audio)?;
        assert_eq!(path.metadata()?.len(), original);
        assert!(result.metadata()?.len() <= 5_000_000);
        if audio {
            assert_ne!(path, result, "Test input must exercise the encoder");
            println!(
                "SHARE elapsed_ms={} bytes={} duration_ms={}",
                t.elapsed().as_millis(),
                result.metadata()?.len(),
                inspect_movie(&result)?.millis
            );
        } else {
            assert_eq!(path, result)
        }
    }
    Ok(())
}
