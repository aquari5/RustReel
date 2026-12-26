//! Windows Graphics Capture -> bounded latest frame -> Media Foundation.
use crate::{
    audio::{Inputs, Mixer},
    media::{self, Runtime, Writer},
    Error,
};
use rustreel::{dimensions, Preferences, Session};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant, SystemTime},
};
use windows_capture::{
    capture::{Context, GraphicsCaptureApiHandler},
    frame::Frame,
    graphics_capture_api::InternalCaptureControl,
    monitor::Monitor,
    settings::*,
    window::Window,
};

#[derive(Debug, Clone, Copy)]
pub struct Region {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}
impl Region {
    fn validate(self, (w, h): (u32, u32)) -> Result<Self, Error> {
        if self.width < 16
            || self.height < 16
            || self.x >= w
            || self.y >= h
            || self.width > w - self.x
            || self.height > h - self.y
        {
            Err("The selected area is outside this display. Select it again.".into())
        } else {
            Ok(self)
        }
    }
}

#[derive(Clone, Copy)]
pub enum Source {
    Display(Monitor, Option<Region>),
    Window(Window),
}
pub struct Job {
    pub root: PathBuf,
    pub source: Source,
    pub prefs: Preferences,
    pub inputs: Inputs,
    pub stop: Arc<AtomicBool>,
    pub notices: Sender<Notice>,
}
pub enum Notice {
    Ready(PathBuf),
    Saving,
    Finished(Result<Clip, String>),
}
pub struct Clip {
    pub file: PathBuf,
    pub warning: Option<String>,
    pub frames: u64,
    pub elapsed: Duration,
    pub size: (u32, u32),
    pub skipped: u64,
    pub received: u64,
    pub limited: u64,
}

#[derive(Default)]
struct Slots {
    // At most one unencoded frame is pending, even with a slow encoder.
    latest: Option<Vec<u8>>,
    spare: Option<Vec<u8>>,
    size: (u32, u32),
    skipped: u64,
    received: u64,
    limited: u64,
}
struct Setup {
    worker: thread::Thread,
    prefs: Preferences,
    crop: Option<Region>,
    slots: Arc<Mutex<Slots>>,
}

struct Scale {
    width: usize,
    height: usize,
    columns: Vec<(usize, usize, u32)>,
    rows: Vec<(usize, usize, u32)>,
}
impl Scale {
    fn new((w, h): (u32, u32), (width, height): (u32, u32)) -> Self {
        fn taps(from: u32, to: u32) -> Vec<(usize, usize, u32)> {
            (0..to)
                .map(|p| {
                    let at = ((p as u64 * 2 + 1) * from as u64 * 128 / to as u64)
                        .saturating_sub(128) as u32;
                    let index = (at / 256).min(from - 1);
                    (index as usize, (index + 1).min(from - 1) as usize, at % 256)
                })
                .collect()
        }
        Self {
            width: width as usize,
            height: height as usize,
            columns: taps(w, width),
            rows: taps(h, height),
        }
    }

    fn copy(&self, src: &[u8], pitch: usize, out: &mut Vec<u8>) {
        let stride = self.width * 4;
        out.resize(stride * self.height, 0);
        if self.columns[0].2 == 0
            && self.rows[0].2 == 0
            && self.columns.last().unwrap().0 + 1 == self.width
            && self.rows.last().unwrap().0 + 1 == self.height
        {
            for (dst, row) in out.chunks_exact_mut(stride).zip(src.chunks_exact(pitch)) {
                dst.copy_from_slice(&row[..stride]);
            }
            return;
        }
        for (&(y0, y1, fy), row) in self.rows.iter().zip(out.chunks_exact_mut(stride)) {
            let top = &src[y0 * pitch..(y0 + 1) * pitch];
            let bottom = &src[y1 * pitch..(y1 + 1) * pitch];
            for (&(x0, x1, fx), pixel) in self.columns.iter().zip(row.chunks_exact_mut(4)) {
                for (n, channel) in pixel.iter_mut().take(3).enumerate() {
                    let blend =
                        |s: &[u8]| s[x0 * 4 + n] as u32 * (256 - fx) + s[x1 * 4 + n] as u32 * fx;
                    *channel = ((blend(top) * (256 - fy) + blend(bottom) * fy + 32768) >> 16) as u8;
                }
                pixel[3] = 255;
            }
        }
    }
}

struct Capture {
    setup: Setup,
    geometry: Option<(u32, u32)>,
    scale: Option<Scale>,
    due: i64,
}
impl GraphicsCaptureApiHandler for Capture {
    type Flags = Setup;
    type Error = Error;
    fn new(ctx: Context<Setup>) -> Result<Self, Error> {
        Ok(Self {
            setup: ctx.flags,
            geometry: None,
            scale: None,
            due: 0,
        })
    }
    fn on_frame_arrived(
        &mut self,
        frame: &mut Frame,
        control: InternalCaptureControl,
    ) -> Result<(), Error> {
        let geometry = (frame.width(), frame.height());
        if self.geometry.is_some_and(|g| g != geometry) {
            control.stop();
            return Ok(());
        }
        let pts = frame.timestamp()?.Duration;
        {
            let mut stats = self.setup.slots.lock().unwrap();
            stats.received += 1;
            if pts + 5000 < self.due {
                stats.limited += 1;
                return Ok(());
            }
        }
        let interval = 10_000_000 / self.setup.prefs.fps as i64;
        self.due = if pts > self.due + interval {
            pts + interval
        } else {
            self.due + interval
        };
        let rect = self
            .setup
            .crop
            .unwrap_or(Region {
                x: 0,
                y: 0,
                width: geometry.0,
                height: geometry.1,
            })
            .validate(geometry)?;
        let size = dimensions(rect.width, rect.height, self.setup.prefs.width);
        self.geometry = Some(geometry);
        let transform = self
            .scale
            .get_or_insert_with(|| Scale::new((rect.width, rect.height), size));
        let mut pixels = self
            .setup
            .slots
            .lock()
            .unwrap()
            .spare
            .take()
            .unwrap_or_default();
        {
            let mut mapped = if self.setup.crop.is_some() {
                frame.buffer_crop(rect.x, rect.y, rect.x + rect.width, rect.y + rect.height)?
            } else {
                frame.buffer()?
            };
            let pitch = mapped.row_pitch() as usize;
            transform.copy(mapped.as_raw_buffer(), pitch, &mut pixels);
        }
        let mut slots = self.setup.slots.lock().unwrap();
        slots.size = size;
        if let Some(old) = slots.latest.replace(pixels) {
            slots.skipped += 1;
            slots.spare = Some(old);
        }
        drop(slots);
        self.setup.worker.unpark();
        Ok(())
    }
}

pub fn record(job: Job) -> Result<Clip, Error> {
    match job.source {
        Source::Display(display, crop) => run(job, display, crop),
        Source::Window(window) => {
            if !window.is_valid() {
                return Err("Select a visible window again.".into());
            }
            run(job, window, None)
        }
    }
}

fn run<T: TryInto<GraphicsCaptureItemType> + Send + 'static>(
    job: Job,
    item: T,
    crop: Option<Region>,
) -> Result<Clip, Error> {
    let _runtime = Runtime::start()?;
    let slots = Arc::new(Mutex::new(Slots::default()));
    let settings = Settings::new(
        item,
        if job.prefs.cursor {
            CursorCaptureSettings::WithCursor
        } else {
            CursorCaptureSettings::WithoutCursor
        },
        DrawBorderSettings::Default,
        SecondaryWindowSettings::Default,
        MinimumUpdateIntervalSettings::Default,
        DirtyRegionSettings::Default,
        ColorFormat::Bgra8,
        Setup {
            prefs: job.prefs,
            crop,
            slots: slots.clone(),
            worker: thread::current(),
        },
    );
    let control = Capture::start_free_threaded(settings)
        .map_err(|e| format!("Windows capture unavailable. {e}"))?;
    let mut session = Session::new(job.root.clone());
    let result = encode(&job, &slots, &mut session, || control.is_finished());
    let stopped = if control.is_finished() {
        control.wait()
    } else {
        control.stop()
    };
    if let Err(e) = stopped {
        session.abort();
        return Err(format!("Capture ended. {e}").into());
    }
    let (writer, size, elapsed, frames) = match result {
        Ok(output) => output,
        Err(e) => {
            session.abort();
            return Err(e);
        }
    };
    writer.finish()?;
    let original = session.finish()?.to_owned();
    let (file, warning) = match media::share(&original, size, job.prefs, job.inputs.enabled()) {
        Ok(file) => (file, None),
        Err(e) => (
            original,
            Some(format!("Original saved. {e} Clipboard unchanged.")),
        ),
    };
    let stats = slots.lock().unwrap();
    let (skipped, received, limited) = (stats.skipped, stats.received, stats.limited);
    Ok(Clip {
        file,
        warning,
        frames,
        elapsed,
        size,
        skipped,
        received,
        limited,
    })
}

type Encoded = (Writer, (u32, u32), Duration, u64);
fn encode(
    job: &Job,
    shared: &Mutex<Slots>,
    session: &mut Session,
    ended: impl Fn() -> bool,
) -> Result<Encoded, Error> {
    let wait = Instant::now();
    let size = loop {
        if job.stop.load(Ordering::Acquire) {
            return Err("Recording canceled.".into());
        }
        if ended() || wait.elapsed() > Duration::from_secs(12) {
            return Err("No video frames received.".into());
        }
        let size = shared.lock().unwrap().size;
        if size.0 > 0 {
            break size;
        }
        thread::park_timeout(Duration::from_millis(20));
    };
    let stamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)?
        .as_secs()
        .to_string();
    let file = session.begin(&stamp)?.to_owned();
    let writer = Writer::new(&file, size, job.prefs.fps, job.inputs.enabled())?;
    if job.stop.load(Ordering::Acquire) {
        return Err("Recording canceled.".into());
    }
    let mut mixer = Mixer::open(job.inputs)?;
    let mut current = {
        let mut slots = shared.lock().unwrap();
        slots.skipped = 0;
        slots.received = 1;
        slots.limited = 0;
        slots.latest.take().ok_or("Missing initial frame.")?
    };
    let start = Instant::now();
    session.started();
    job.notices.send(Notice::Ready(file))?;
    let interval = 10_000_000 / job.prefs.fps as i64;
    let (mut pts, mut frames) = (0, 0);
    loop {
        let now = (start.elapsed().as_nanos() / 100) as i64;
        let done = job.stop.load(Ordering::Acquire) || ended();
        let delta = now - pts;
        // Keep variable-frame-rate timestamps. Static desktops still get
        // periodic samples, allowing the muxer to interleave a live audio track.
        // The capture callback already rate-limits WGC timestamps.
        let next = if !done && delta > 0 {
            shared.lock().unwrap().latest.take()
        } else {
            None
        };
        if done || next.is_some() || delta >= 2_500_000 {
            let duration = delta.max(if done && frames == 0 { interval } else { 1 });
            writer.frame(&current, pts, duration)?;
            pts += duration;
            frames += 1;
            if let Some(next) = next {
                shared.lock().unwrap().spare = Some(std::mem::replace(&mut current, next));
            }
        }
        mixer.update(&writer, if done { pts } else { now }, done)?;
        if done {
            break;
        }
        thread::park_timeout(Duration::from_millis(if job.inputs.enabled() {
            10
        } else {
            20
        }));
    }
    let elapsed = start.elapsed();
    session.stop();
    let _ = job.notices.send(Notice::Saving);
    Ok((writer, size, elapsed, frames))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scale_strips_row_padding_and_blends() {
        let mut out = vec![];
        let row = [0, 0, 0, 255, 200, 40, 120, 255, 0, 0, 0, 0];
        let input = [row, row].concat();
        Scale::new((2, 2), (2, 2)).copy(&input, 12, &mut out);
        assert_eq!(out, [&row[..8], &row[..8]].concat());
        Scale::new((2, 2), (1, 1)).copy(&input, 12, &mut out);
        assert_eq!(out, [100, 20, 60, 255]);
    }
    #[test]
    fn reject_out_of_bounds_region() {
        let crop = Region {
            x: 20,
            y: 10,
            width: 100,
            height: 64,
        };
        assert!(crop.validate((120, 74)).is_ok());
        assert!(crop.validate((119, 74)).is_err());
        assert!(Region {
            x: u32::MAX,
            ..crop
        }
        .validate((1920, 1080))
        .is_err());
    }
}
