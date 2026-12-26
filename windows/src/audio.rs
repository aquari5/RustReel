//! Opt-in WASAPI endpoints. Timestamps are aligned on QPC before mixing.
//! A silent loopback endpoint can send no packets for several minutes.
use crate::{media::Writer, Error};
use std::collections::VecDeque;
use windows::Win32::{
    Media::Audio::*,
    System::{
        Com::{CoCreateInstance, CLSCTX_ALL},
        Performance::{QueryPerformanceCounter, QueryPerformanceFrequency},
    },
};

#[derive(Clone, Copy, Default)]
pub struct Inputs {
    pub system: bool,
    pub mic: bool,
}
impl Inputs {
    pub fn enabled(self) -> bool {
        self.system || self.mic
    }
}

fn counter() -> Result<u64, Error> {
    let (mut value, mut freq) = (0, 0);
    unsafe {
        QueryPerformanceFrequency(&mut freq)?;
        QueryPerformanceCounter(&mut value)?;
    }
    Ok((i128::from(value) * 10_000_000 / i128::from(freq)) as u64)
}

#[derive(Default)]
struct Timeline {
    first: u64,
    pcm: VecDeque<i16>,
}
impl Timeline {
    fn append(&mut self, at: u64, frames: usize, data: Option<&[i16]>) {
        let end = self.first + self.pcm.len() as u64 / 2;
        // Allow sub-millisecond device timestamp jitter without splicing every packet.
        let at = if at.abs_diff(end) < 24 { end } else { at };
        if at > end {
            let gap = at - end;
            if gap > 48000 {
                self.pcm.clear();
                self.first = at;
            } else {
                self.pcm.resize(self.pcm.len() + gap as usize * 2, 0);
            }
        }
        let skip = (end.saturating_sub(at) as usize).min(frames) * 2;
        if let Some(samples) = data {
            self.pcm.extend(&samples[skip..frames * 2]);
        } else {
            self.pcm.resize(self.pcm.len() + frames * 2 - skip, 0);
        }
    }

    fn take(&mut self, at: u64) -> [i32; 2] {
        while self.first < at && !self.pcm.is_empty() {
            self.pcm.pop_front();
            self.pcm.pop_front();
            self.first += 1;
        }
        if self.first > at {
            return [0, 0];
        }
        self.first = at + 1;
        [
            self.pcm.pop_front().unwrap_or_default() as i32,
            self.pcm.pop_front().unwrap_or_default() as i32,
        ]
    }
}

struct Endpoint {
    client: IAudioClient,
    capture: IAudioCaptureClient,
    timeline: Timeline,
}
impl Endpoint {
    fn new(loopback: bool) -> Result<Self, Error> {
        let format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: 2,
            nSamplesPerSec: 48000,
            nAvgBytesPerSec: 192000,
            nBlockAlign: 4,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        unsafe {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let device = enumerator
                .GetDefaultAudioEndpoint(if loopback { eRender } else { eCapture }, eConsole)?;
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            let flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY
                | if loopback {
                    AUDCLNT_STREAMFLAGS_LOOPBACK
                } else {
                    0
                };
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 2_000_000, 0, &format, None)?;
            let capture = client.GetService::<IAudioCaptureClient>()?;
            client.Start()?;
            Ok(Self {
                client,
                capture,
                timeline: Timeline::default(),
            })
        }
    }
    fn poll(&mut self, epoch: u64) -> Result<(), Error> {
        unsafe {
            while self.capture.GetNextPacketSize()? != 0 {
                let (mut ptr, mut n, mut flags, mut time) = (std::ptr::null_mut(), 0, 0, 0);
                self.capture
                    .GetBuffer(&mut ptr, &mut n, &mut flags, None, Some(&mut time))?;
                let data = if ptr.is_null() || flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 {
                    None
                } else {
                    Some(std::slice::from_raw_parts(
                        ptr.cast::<i16>(),
                        n as usize * 2,
                    ))
                };
                let start =
                    if time == 0 || flags & AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR.0 as u32 != 0 {
                        self.timeline.first + self.timeline.pcm.len() as u64 / 2
                    } else {
                        time.saturating_sub(epoch).saturating_mul(48000) / 10_000_000
                    };
                self.timeline.append(start, n as usize, data);
                self.capture.ReleaseBuffer(n)?;
            }
        }
        Ok(())
    }
}
impl Drop for Endpoint {
    fn drop(&mut self) {
        unsafe {
            let _ = self.client.Stop();
        }
    }
}

fn mix(inputs: &mut [&mut Timeline], first: u64, frame_count: u64) -> Vec<i16> {
    let mut buffer = Vec::with_capacity(frame_count as usize * 2);
    for at in first..first + frame_count {
        let mut out = [0i32; 2];
        for timeline in inputs.iter_mut() {
            let sample = timeline.take(at);
            out[0] += sample[0];
            out[1] += sample[1];
        }
        for channel in out {
            buffer.push((channel / inputs.len() as i32) as i16);
        }
    }
    buffer
}

pub struct Mixer {
    sources: Vec<Endpoint>,
    epoch: u64,
    first: u64,
}
impl Mixer {
    pub fn open(inputs: Inputs) -> Result<Self, Error> {
        let mut sources = vec![];
        if inputs.system {
            sources.push(Endpoint::new(true).map_err(|e| {
                format!("Cannot record the default output. Check your playback device. {e}")
            })?);
        }
        if inputs.mic {
            sources.push(Endpoint::new(false).map_err(|e|format!("Cannot record the microphone. Check the input and microphone privacy settings. {e}"))?);
        }
        Ok(Self {
            sources,
            epoch: counter()?,
            first: 0,
        })
    }
    pub fn update(&mut self, writer: &Writer, ticks: i64, finish: bool) -> Result<(), Error> {
        if self.sources.is_empty() {
            return Ok(());
        }
        // Give the slower device 60 ms to deliver each packet.
        let end = (ticks.max(0) as u64 * 48000 / 10_000_000).saturating_sub(if finish {
            0
        } else {
            2880
        });
        for input in &mut self.sources {
            input.poll(self.epoch)?;
        }
        let mut timelines: Vec<_> = self.sources.iter_mut().map(|s| &mut s.timeline).collect();
        while end > self.first {
            let n = (end - self.first).min(960);
            if n < 480 && !finish {
                break;
            }
            writer.pcm(&mix(&mut timelines, self.first, n), self.first)?;
            self.first += n;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sums_without_clipping_and_pads_gaps() {
        let mut a = Timeline::default();
        let mut b = Timeline::default();
        a.append(0, 2, Some(&[32767, -32768, 200, -200]));
        b.append(0, 1, Some(&[32767, -32768]));
        b.append(32, 1, Some(&[-80, 160]));
        assert_eq!(
            mix(&mut [&mut a, &mut b], 0, 3),
            [32767, -32768, 100, -100, 0, 0]
        );
        assert_eq!(mix(&mut [&mut b], 32, 1), [-80, 160]);
        b.append(1200000, 1, None);
        assert!(b.pcm.len() <= 2);
    }
    #[test]
    fn audio_off_opens_no_endpoints() {
        assert!(!Inputs::default().enabled());
        assert!(Mixer::open(Inputs::default()).unwrap().sources.is_empty());
    }
}
