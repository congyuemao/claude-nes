//! Single-scanline 2C02 composite video. Each PPU dot emits eight samples of
//! a twelve-phase color carrier. We decode a centered, twelve-sample boxcar
//! every four samples, giving two RGBA pixels per dot (512 × 240). See the
//! [NESdev signal description](https://www.nesdev.org/wiki/NTSC_video).

use crate::{palette, HEIGHT, WIDTH};

pub const OUTPUT_WIDTH: usize = WIDTH * 2;
const SCALE: i16 = 4096;

/// Four samples of voltage after synchronous YIQ demodulation and the linear
/// RGB matrix. The matrix distributes over addition, so we can apply it once
/// at table construction. Clipping and gamma must wait until after summation.
type PartialRgb = [i16; 3];

pub struct NtscFilter {
    // Indexed by start phase and 9-bit pixel. One entry is half a PPU dot.
    halves: Vec<PartialRgb>,
    gamma: Box<[u8]>,
}

impl Default for NtscFilter {
    fn default() -> Self {
        Self::new()
    }
}

impl NtscFilter {
    pub fn new() -> Self {
        let mut halves = Vec::with_capacity(12 * 512);
        for start in 0..12 {
            for pixel in 0..512 {
                let (mut y, mut i, mut q) = (0.0, 0.0, 0.0);
                for offset in 0..4 {
                    let phase = (start + offset) % 12;
                    let v = palette::composite_sample(pixel, phase);
                    let angle = std::f32::consts::PI / 6.0 * phase as f32;
                    y += v;
                    i += v * angle.cos();
                    q += v * angle.sin();
                }
                halves
                    .push(palette::yiq_to_rgb(y, i, q).map(|v| (v * SCALE as f32).round() as i16));
            }
        }
        let gamma = (0..=SCALE)
            .map(|v| palette::to_byte(v as f32 / SCALE as f32))
            .collect();
        Self { halves, gamma }
    }

    /// Decode a 256 × 240 frame using the phase of the first sample on each
    /// line (0..12). Extend the edge colors beyond the active picture with the
    /// carrier still running. Reuse `out` across frames to avoid allocations.
    pub fn render(&self, frame: &[u16], line_phases: &[u8; HEIGHT], out: &mut Vec<u8>) {
        assert_eq!(frame.len(), WIDTH * HEIGHT);
        out.resize(OUTPUT_WIDTH * HEIGHT * 4, 0);
        for ((row, &phase), rgba) in frame
            .chunks_exact(WIDTH)
            .zip(line_phases)
            .zip(out.chunks_exact_mut(OUTPUT_WIDTH * 4))
        {
            // For either output sample the window covers the whole current
            // dot plus the adjacent four samples on its left or right.
            let mut phase = usize::from(phase) % 12;
            let mut left = self.half((phase + 8) % 12, row[0]);
            let mut first = self.half(phase, row[0]);
            for (x, pair) in rgba.chunks_exact_mut(8).enumerate() {
                let second = self.half((phase + 4) % 12, row[x]);
                phase = (phase + 8) % 12;
                let right = self.half(phase, row[(x + 1).min(WIDTH - 1)]);
                for c in 0..3 {
                    let dot = first[c] + second[c];
                    pair[c] = self.gamma[(dot + left[c]).clamp(0, SCALE) as usize];
                    pair[4 + c] = self.gamma[(dot + right[c]).clamp(0, SCALE) as usize];
                }
                pair[3] = 255;
                pair[7] = 255;
                left = second;
                first = right;
            }
        }
    }

    #[inline]
    fn half(&self, phase: usize, pixel: u16) -> PartialRgb {
        self.halves[phase * 512 + usize::from(pixel & 0x1ff)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookup_matches_a_twelve_sample_decoder_including_both_edges() {
        let frame: Vec<u16> = (0..WIDTH * HEIGHT)
            .map(|i| ((i * 211) & 511) as u16)
            .collect();
        let phases = std::array::from_fn(|y| (y % 12) as u8);
        let mut rgba = Vec::new();
        NtscFilter::new().render(&frame, &phases, &mut rgba);
        assert_eq!(rgba.len(), OUTPUT_WIDTH * HEIGHT * 4);
        for row in 0..12 {
            for x in 0..OUTPUT_WIDTH {
                let start = x as i32 * 4 - 4;
                let (mut y, mut i, mut q) = (0.0, 0.0, 0.0);
                for sample in start..start + 12 {
                    let dot = sample.div_euclid(8).clamp(0, WIDTH as i32 - 1) as usize;
                    let phase = (sample + i32::from(phases[row])).rem_euclid(12);
                    let v = palette::composite_sample(frame[row * WIDTH + dot].into(), phase);
                    let angle = std::f32::consts::PI / 6.0 * phase as f32;
                    y += v;
                    i += v * angle.cos();
                    q += v * angle.sin();
                }
                let rgb = palette::yiq_to_rgb(y, i, q).map(palette::to_byte);
                let pixel = &rgba[(row * OUTPUT_WIDTH + x) * 4..][..4];
                for c in 0..3 {
                    assert!(pixel[c].abs_diff(rgb[c]) <= 1);
                }
                assert_eq!(pixel[3], 255);
            }
        }
    }
}
