//! BGRA scaling for the Windows capture callback. All paths operate on
//! pitched input, write into a reusable buffer, and preserve the original
//! fixed-point bilinear filter at the center of each destination pixel.
pub(crate) struct Scale {
    width: usize,
    height: usize,
    filter: Filter,
}

enum Filter {
    Copy,
    Half,
    Third,
    TwoThirds,
    Bilinear {
        columns: Vec<(usize, usize, u32)>,
        rows: Vec<(usize, usize, u32)>,
    },
}

fn taps(from: u32, to: u32) -> Vec<(usize, usize, u32)> {
    (0..to)
        .map(|p| {
            let at =
                ((p as u64 * 2 + 1) * from as u64 * 128 / to as u64).saturating_sub(128) as u32;
            let index = (at / 256).min(from - 1);
            (index as usize, (index + 1).min(from - 1) as usize, at % 256)
        })
        .collect()
}

impl Scale {
    pub(crate) fn new((w, h): (u32, u32), (width, height): (u32, u32)) -> Self {
        let filter = if (w, h) == (width, height) {
            Filter::Copy
        } else if Some(w) == width.checked_mul(2) && Some(h) == height.checked_mul(2) {
            Filter::Half
        } else if Some(w) == width.checked_mul(3) && Some(h) == height.checked_mul(3) {
            Filter::Third
        } else if 2 * u64::from(w) == 3 * u64::from(width)
            && 2 * u64::from(h) == 3 * u64::from(height)
        {
            Filter::TwoThirds
        } else {
            let columns = taps(w, width);
            let rows = taps(h, height);
            // Preserve the existing one-pixel trim for odd source dimensions.
            let aligned =
                |v: &[(usize, usize, u32)]| v[0].2 == 0 && v.last().unwrap().0 + 1 == v.len();
            if aligned(&columns) && aligned(&rows) {
                Filter::Copy
            } else {
                Filter::Bilinear { columns, rows }
            }
        };
        Self {
            width: width as usize,
            height: height as usize,
            filter,
        }
    }

    pub(crate) fn copy(&self, src: &[u8], pitch: usize, out: &mut Vec<u8>) {
        let stride = self.width * 4;
        out.resize(stride * self.height, 0);
        match &self.filter {
            Filter::Copy if stride == pitch => {
                let len = out.len();
                out.copy_from_slice(&src[..len]);
            }
            Filter::Copy => {
                for (d, s) in out.chunks_exact_mut(stride).zip(src.chunks_exact(pitch)) {
                    d.copy_from_slice(&s[..stride]);
                }
            }
            Filter::Half => {
                for (d, pair) in out
                    .chunks_exact_mut(stride)
                    .zip(src.chunks_exact(2 * pitch))
                {
                    let (u, v) = pair.split_at(pitch);
                    for ((top, bottom), pixel) in u
                        .chunks_exact(8)
                        .zip(v.chunks_exact(8))
                        .zip(d.chunks_exact_mut(4))
                    {
                        // One 64-bit load per row, spanning two pixels. Each
                        // 16-bit lane has room for 4 * 255 plus rounding.
                        let u = u64::from_le_bytes(top.try_into().unwrap());
                        let v = u64::from_le_bytes(bottom.try_into().unwrap());
                        let average = |a: u64, b: u64| {
                            const MASK: u64 = 0x00ff_00ff_00ff_00ff;
                            let vertical = (a & MASK) + (b & MASK);
                            let sum = (vertical & 0xffff_ffff) + (vertical >> 32);
                            (((sum + 0x0002_0002) >> 2) as u32) & 0x00ff_00ff
                        };
                        let br = average(u, v);
                        let g = average(u >> 8, v >> 8) & 0xff;
                        pixel.copy_from_slice(&(br | (g << 8) | 0xff00_0000).to_le_bytes());
                    }
                }
            }
            Filter::Third => {
                // In a 3:1 resize every bilinear tap lands exactly on the
                // middle pixel of a 3x3 block. No interpolation is necessary.
                for (row, block) in out
                    .chunks_exact_mut(stride)
                    .zip(src.chunks_exact(3 * pitch))
                {
                    let middle = &block[pitch..2 * pitch];
                    for (dst, triple) in row.chunks_exact_mut(4).zip(middle.chunks_exact(12)) {
                        dst.copy_from_slice(&[triple[4], triple[5], triple[6], 255]);
                    }
                }
            }
            Filter::TwoThirds => {
                // Three source pixels map to two output pixels with weights
                // (3,1) and (1,3). Round only once after both dimensions.
                for (pair, block) in out
                    .chunks_exact_mut(2 * stride)
                    .zip(src.chunks_exact(3 * pitch))
                {
                    let (top, bot) = pair.split_at_mut(stride);
                    let (a, rest) = block.split_at(pitch);
                    let (b, c) = rest.split_at(pitch);
                    for (((a, b), c), (t, d)) in a
                        .chunks_exact(12)
                        .zip(b.chunks_exact(12))
                        .zip(c.chunks_exact(12))
                        .zip(top.chunks_exact_mut(8).zip(bot.chunks_exact_mut(8)))
                    {
                        for i in 0..3 {
                            let left = |row: &[u8]| 3 * row[i] as u16 + row[4 + i] as u16;
                            let right = |row: &[u8]| 3 * row[8 + i] as u16 + row[4 + i] as u16;
                            let blend = |s: u16, mid: u16| ((3 * s + mid + 8) >> 4) as u8;
                            t[i] = blend(left(a), left(b));
                            t[i + 4] = blend(right(a), right(b));
                            d[i] = blend(left(c), left(b));
                            d[i + 4] = blend(right(c), right(b));
                        }
                        t[3] = 255;
                        t[7] = 255;
                        d[3] = 255;
                        d[7] = 255;
                    }
                }
            }
            Filter::Bilinear { columns, rows } => {
                for (&(y0, y1, fy), row) in rows.iter().zip(out.chunks_exact_mut(stride)) {
                    let top = &src[y0 * pitch..(y0 + 1) * pitch];
                    let bottom = &src[y1 * pitch..(y1 + 1) * pitch];
                    for (&(x0, x1, fx), pixel) in columns.iter().zip(row.chunks_exact_mut(4)) {
                        for (n, channel) in pixel.iter_mut().take(3).enumerate() {
                            let blend = |s: &[u8]| {
                                s[x0 * 4 + n] as u32 * (256 - fx) + s[x1 * 4 + n] as u32 * fx
                            };
                            *channel = ((blend(top) * (256 - fy) + blend(bottom) * fy + 32768)
                                >> 16) as u8;
                        }
                        pixel[3] = 255;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{hint::black_box, time::Instant};

    fn sample(w: u32, h: u32, padding: usize) -> (Vec<u8>, usize) {
        let pitch = w as usize * 4 + padding;
        let mut state = 123u32;
        let raw = (0..pitch * h as usize)
            .map(|_| {
                state = state.wrapping_mul(1664525).wrapping_add(1013904223);
                (state >> 24) as u8
            })
            .collect();
        (raw, pitch)
    }

    fn reference((w, h): (u32, u32), (x, y): (u32, u32)) -> Scale {
        Scale {
            width: x as usize,
            height: y as usize,
            filter: Filter::Bilinear {
                columns: taps(w, x),
                rows: taps(h, y),
            },
        }
    }

    #[test]
    fn exact_filters_match_general_bilinear_including_rounding_and_alpha() {
        let mut actual = vec![0xaa; 100];
        let mut expected = Vec::new();
        for (src, dst) in [
            ((2, 2), (1, 1)),
            ((34, 22), (17, 11)),
            ((3, 3), (1, 1)),
            ((51, 99), (17, 33)),
            ((384, 216), (128, 72)),
            ((3, 3), (2, 2)),
            ((99, 57), (66, 38)),
            ((216, 384), (108, 192)),
            ((288, 162), (192, 108)),
            ((153, 121), (96, 66)),
        ] {
            for padding in [0, 4, 52, 256] {
                let (raw, pitch) = sample(src.0, src.1, padding);
                Scale::new(src, dst).copy(&raw, pitch, &mut actual);
                reference(src, dst).copy(&raw, pitch, &mut expected);
                assert_eq!(actual, expected, "{src:?} -> {dst:?}, pitch {pitch}");
            }
        }
        let all_white = [255u8; 16];
        Scale::new((2, 2), (1, 1)).copy(&all_white, 8, &mut actual);
        assert_eq!(actual, [255, 255, 255, 255]);
    }

    #[test]
    fn copy_handles_padding_and_even_crop() {
        for (src, dst) in [((1280, 720), (1280, 720)), ((1919, 1079), (1918, 1078))] {
            for padding in [0, 40] {
                let (raw, pitch) = sample(src.0, src.1, padding);
                let mut result = Vec::new();
                Scale::new(src, dst).copy(&raw, pitch, &mut result);
                let row = dst.0 as usize * 4;
                assert_eq!(result.len(), row * dst.1 as usize);
                for (y, line) in result.chunks_exact(row).enumerate() {
                    assert_eq!(line, &raw[y * pitch..y * pitch + row]);
                }
            }
        }
    }

    #[test]
    #[ignore = "release microbenchmark, no display required"]
    fn measure_scaling() {
        for (src, dst) in [
            ((3840, 2160), (1920, 1080)),
            ((1920, 1080), (1280, 720)),
            ((2560, 1440), (1280, 720)),
            ((3840, 2160), (2560, 1440)),
            ((3840, 2160), (1280, 720)),
        ] {
            let (raw, pitch) = sample(src.0, src.1, 0);
            let filters = [reference(src, dst), Scale::new(src, dst)];
            let mut images = [Vec::new(), Vec::new()];
            let mut times = [Vec::new(), Vec::new()];
            for trial in 0..18 {
                for i in [trial % 2, 1 - trial % 2] {
                    let start = Instant::now();
                    filters[i].copy(black_box(&raw), pitch, black_box(&mut images[i]));
                    if trial >= 3 {
                        times[i].push(start.elapsed().as_nanos())
                    }
                }
            }
            assert!(images[0] == images[1]);
            let [old, new] = times.map(|mut v| {
                v.sort_unstable();
                v[v.len() / 2] as f64 / 1e6
            });
            println!("SCALER {}x{} -> {}x{} reference_ms={old:.4} fast_ms={new:.4} ratio={:.2} identical=true",
                src.0,src.1,dst.0,dst.1,old/new);
        }
    }
}
