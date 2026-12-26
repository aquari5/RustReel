//! Windows Media Foundation sink. A single worker owns COM, the writer and
//! WASAPI clients. WriteSample applies backpressure instead of queuing raw frames.
use crate::Error;
use rustreel::{inspect_movie, Preferences, SharePlan};
use std::path::{Path, PathBuf};
use windows::{
    core::{HSTRING, PCWSTR},
    Media::{
        MediaProperties::{MediaEncodingProfile, VideoEncodingQuality},
        Transcoding::MediaTranscoder,
    },
    Storage::{FileAccessMode, StorageFile},
    Win32::{
        Media::MediaFoundation::*,
        System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED},
    },
};

pub struct Runtime(());
impl Runtime {
    pub fn start() -> Result<Self, Error> {
        unsafe {
            RoInitialize(RO_INIT_MULTITHREADED)?;
            if let Err(e) = MFStartup(MF_VERSION, MFSTARTUP_FULL) {
                RoUninitialize();
                return Err(e.into());
            }
        }
        Ok(Self(()))
    }
}
impl Drop for Runtime {
    fn drop(&mut self) {
        unsafe {
            let _ = MFShutdown();
            RoUninitialize();
        }
    }
}

fn pair(a: u32, b: u32) -> u64 {
    (u64::from(a) << 32) | u64::from(b)
}

unsafe fn video_type(
    (width, height): (u32, u32),
    fps: u32,
    raw: bool,
) -> windows::core::Result<IMFMediaType> {
    let t = MFCreateMediaType()?;
    t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
    t.SetUINT64(&MF_MT_FRAME_SIZE, pair(width, height))?;
    t.SetUINT64(&MF_MT_FRAME_RATE, pair(fps, 1))?;
    t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
    t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
    if raw {
        t.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
        t.SetUINT32(&MF_MT_DEFAULT_STRIDE, width * 4)?;
        t.SetUINT32(&MF_MT_ALL_SAMPLES_INDEPENDENT, 1)?;
    } else {
        t.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)?;
        let rate = (u64::from(width) * u64::from(height) * u64::from(fps) / 10)
            .clamp(2_000_000, 42_000_000);
        t.SetUINT32(&MF_MT_AVG_BITRATE, rate as u32)?;
    }
    Ok(t)
}

unsafe fn audio_type(raw: bool) -> windows::core::Result<IMFMediaType> {
    let t = MFCreateMediaType()?;
    t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
    t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
    t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, 48000)?;
    t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
    if raw {
        t.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
        t.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
        t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 192000)?;
    } else {
        t.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_AAC)?;
        t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 16000)?;
        t.SetUINT32(&MF_MT_AAC_PAYLOAD_TYPE, 0)?;
    }
    Ok(t)
}

pub struct Writer {
    sink: IMFSinkWriter,
    video: u32,
    audio: Option<u32>,
    bytes: usize,
}

impl Writer {
    pub fn new(path: &Path, size: (u32, u32), fps: u32, sound: bool) -> Result<Self, Error> {
        let file = HSTRING::from(path.as_os_str());
        unsafe {
            let mut attributes = None;
            MFCreateAttributes(&mut attributes, 1)?;
            let attributes = attributes.unwrap();
            attributes.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
            let sink = MFCreateSinkWriterFromURL(PCWSTR(file.as_ptr()), None, &attributes)?;
            let video = sink.AddStream(&video_type(size, fps, false)?)?;
            let audio = if sound {
                Some(sink.AddStream(&audio_type(false)?)?)
            } else {
                None
            };
            sink.SetInputMediaType(video,&video_type(size,fps,true)?,None)
                .map_err(|e|format!("Cannot start the H.264 encoder ({e}). Check the Windows Media Feature Pack."))?;
            if let Some(id) = audio {
                sink.SetInputMediaType(id, &audio_type(true)?, None)
                    .map_err(|e| format!("AAC encoder unavailable ({e})"))?;
            }
            sink.BeginWriting()?;
            Ok(Self {
                sink,
                video,
                audio,
                bytes: size.0 as usize * size.1 as usize * 4,
            })
        }
    }

    fn sample(&self, stream: u32, bytes: &[u8], start: i64, duration: i64) -> Result<(), Error> {
        let count = u32::try_from(bytes.len())?;
        unsafe {
            let buffer = MFCreateMemoryBuffer(count)?;
            let mut data = std::ptr::null_mut();
            buffer.Lock(&mut data, None, None)?;
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), data, bytes.len());
            buffer.Unlock()?;
            buffer.SetCurrentLength(count)?;
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buffer)?;
            sample.SetSampleTime(start)?;
            sample.SetSampleDuration(duration)?;
            self.sink.WriteSample(stream, &sample)?;
        }
        Ok(())
    }

    pub fn frame(&self, bgra: &[u8], start: i64, duration: i64) -> Result<(), Error> {
        if bgra.len() != self.bytes || duration <= 0 {
            return Err("Invalid frame geometry or timing".into());
        }
        self.sample(self.video, bgra, start, duration)
    }

    pub fn pcm(&self, stereo: &[i16], first: u64) -> Result<(), Error> {
        let id = self.audio.ok_or("Audio is disabled")?;
        if stereo.len() % 2 != 0 || stereo.is_empty() {
            return Err("Invalid PCM sample".into());
        }
        let ticks = |n: u64| (n * 10_000_000 / 48000) as i64;
        let bytes = unsafe {
            std::slice::from_raw_parts(stereo.as_ptr().cast::<u8>(), std::mem::size_of_val(stereo))
        };
        self.sample(
            id,
            bytes,
            ticks(first),
            ticks(first + stereo.len() as u64 / 2) - ticks(first),
        )
    }
    pub fn finish(self) -> Result<(), Error> {
        unsafe {
            self.sink.Finalize()?;
        }
        Ok(())
    }
}

fn transcode(source: &Path, plan: &SharePlan, fps: u32, audio: bool) -> Result<(), Error> {
    // File creation is exclusive. Never replace the original or an existing share.
    std::fs::File::create_new(&plan.pending)?;
    let open = |file: &Path, mode| -> Result<_, Error> {
        // WinRT accepts DOS paths only, including when Cargo uses mixed separators.
        let normalized: PathBuf = file.components().collect();
        let storage = StorageFile::GetFileFromPathAsync(&HSTRING::from(normalized.as_os_str()))?
            .join()
            .map_err(|e| format!("Windows cannot access the clip for export ({e})"))?;
        Ok(storage
            .OpenAsync(mode)?
            .join()
            .map_err(|e| format!("Cannot open the export stream ({e})"))?)
    };
    let input = open(source, FileAccessMode::Read)?;
    let output = open(&plan.pending, FileAccessMode::ReadWrite)?;
    let profile = MediaEncodingProfile::CreateMp4(VideoEncodingQuality::HD1080p)?;
    let video = profile.Video()?;
    video.SetWidth(plan.width)?;
    video.SetHeight(plan.height)?;
    video.SetBitrate(plan.bitrate)?;
    video.FrameRate()?.SetNumerator(fps)?;
    video.FrameRate()?.SetDenominator(1)?;
    if audio {
        profile.Audio()?.SetBitrate(128000)?;
    } else {
        profile.SetAudio(None)?;
    }
    let encoder = MediaTranscoder::new()?;
    encoder.SetAlwaysReencode(true)?;
    let op = encoder
        .PrepareStreamTranscodeAsync(&input, &output, &profile)?
        .join()
        .map_err(|e| format!("Windows cannot prepare the export ({e})"))?;
    if !op.CanTranscode()? {
        return Err(format!("Windows transcoding failed ({:?})", op.FailureReason()?).into());
    }
    op.TranscodeAsync()?
        .join()
        .map_err(|e| format!("Cannot write the share copy ({e})"))?;
    output.Close()?;
    input.Close()?;
    Ok(())
}

pub fn share(
    source: &Path,
    size: (u32, u32),
    prefs: Preferences,
    audio: bool,
) -> Result<PathBuf, Error> {
    let info = inspect_movie(source)?;
    if info.audio != audio {
        return Err("Unexpected audio track count".into());
    }
    let mut previous_bytes = None;
    for pass in 0..2 {
        let Some(mut plan) = SharePlan::new(
            source,
            prefs.max_mb,
            info.millis,
            size,
            if audio { 128000 } else { 0 },
            pass,
        )?
        else {
            return Ok(source.to_owned());
        };
        let mut fps = prefs.fps;
        if let Some(bytes) = previous_bytes {
            // The Windows encoder can overshoot its nominal bitrate on noisy
            // material. Bound pixel rate on retry using the measured overshoot.
            let fraction = (prefs.max_mb as f64 * 750_000.0 / bytes as f64).min(1.0);
            let edge = (plan.width.max(plan.height) as f64 * fraction.sqrt()) as u32;
            (plan.width, plan.height) = rustreel::dimensions(
                size.0,
                size.1,
                edge.max(320).min(plan.width.max(plan.height)),
            );
            fps = fps.min(30);
        }
        transcode(source, &plan, fps, audio)?;
        previous_bytes = Some(plan.pending.metadata()?.len());
        let new = inspect_movie(&plan.pending)?;
        #[cfg(test)]
        println!(
            "EXPORT attempt={pass} target_bps={} bytes={} duration_ms={}",
            plan.bitrate,
            plan.pending.metadata()?.len(),
            new.millis
        );
        if new.audio != audio {
            return Err("Incomplete audio in share copy".into());
        }
        if let Some(path) = plan.publish(new.millis)? {
            return Ok(path);
        }
    }
    Err("Cannot fit the selected size.".into())
}
