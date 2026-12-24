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

/// Half a PPU dot of every 9-bit pixel at every start phase.
type HalfTable = [[PartialRgb; 512]; 12];

pub struct NtscFilter {
    // blends[shift][phase][pixel]: the half dot decoded at `phase`, averaged
    // with the same half decoded `shift` carrier steps later (the other field
    // of a merged pair). Shift 0 is the plain, single-field decode.
    blends: Vec<Box<HalfTable>>,
    gamma: Box<[u8]>,
}

impl Default for NtscFilter {
    fn default() -> Self {
        Self::new()
    }
}

impl NtscFilter {
    pub fn new() -> Self {
        let mut halves: Box<HalfTable> = Box::new([[[0; 3]; 512]; 12]);
        for (start, row) in halves.iter_mut().enumerate() {
            for (pixel, half) in row.iter_mut().enumerate() {
                let phases = (0..4).map(|offset| (start as i32 + offset) % 12);
                *half = palette::demodulate(pixel as u32, phases).map(|v| (v * SCALE as f32).round() as i16);
            }
        }
        let blends = (0..12)
            .map(|shift| {
                let mut table: Box<HalfTable> = Box::new([[[0; 3]; 512]; 12]);
                for (phase, row) in table.iter_mut().enumerate() {
                    let (a, b) = (&halves[phase], &halves[(phase + shift) % 12]);
                    for (pixel, half) in row.iter_mut().enumerate() {
                        *half = std::array::from_fn(|c| ((i32::from(a[pixel][c]) + i32::from(b[pixel][c])) / 2) as i16);
                    }
                }
                table
            })
            .collect();
        let gamma = (0..=SCALE)
            .map(|v| palette::to_byte(v as f32 / SCALE as f32))
            .collect();
        Self { blends, gamma }
    }

    /// Decode a 256 × 240 frame using the phase of the first sample on each
    /// line (0..12). Extend the edge colors beyond the active picture with the
    /// carrier still running. Reuse `out` across frames to avoid allocations.
    pub fn render(&self, frame: &[u16], line_phases: &[u8; HEIGHT], out: &mut Vec<u8>) {
        self.render_fields(frame, line_phases, None, out);
    }

    /// Decode each line at its own phase and at `other_phases` (the previous
    /// frame's, from `Ppu::ntsc_previous_line_phases`) and average the two.
    /// With rendering on, the 2C02 alternates between two carrier phases every
    /// frame, so its color fringes flip at 30 Hz. A CRT viewer's eye blends
    /// the pair; on an LCD it reads as shimmer. Both frames of the pair give
    /// the same blended picture, which stays still.
    pub fn render_merged(
        &self,
        frame: &[u16],
        line_phases: &[u8; HEIGHT],
        other_phases: &[u8; HEIGHT],
        out: &mut Vec<u8>,
    ) {
        self.render_fields(frame, line_phases, Some(other_phases), out);
    }

    fn render_fields(
        &self,
        frame: &[u16],
        line_phases: &[u8; HEIGHT],
        other_phases: Option<&[u8; HEIGHT]>,
        out: &mut Vec<u8>,
    ) {
        assert_eq!(frame.len(), WIDTH * HEIGHT);
        out.resize(OUTPUT_WIDTH * HEIGHT * 4, 0);
        if let Some(palette) = crate::rgb::palette(frame[0]) {
            // An arcade cabinet's monitor gets RGB. There is no carrier whose
            // artifacts could be shown, only pixels of the same shape.
            for (&pixel, pair) in frame.iter().zip(out.as_chunks_mut::<8>().0) {
                let rgba = (palette[usize::from(pixel & 0x1ff)] << 8 | 0xff).to_be_bytes();
                pair[..4].copy_from_slice(&rgba);
                pair[4..].copy_from_slice(&rgba);
            }
            return;
        }
        for (y, (row, rgba)) in frame
            .as_chunks::<WIDTH>()
            .0
            .iter()
            .zip(out.as_chunks_mut::<{ OUTPUT_WIDTH * 4 }>().0)
            .enumerate()
        {
            let mut phase = usize::from(line_phases[y]) % 12;
            // Both decodes advance in step, so the other field stays a fixed
            // number of carrier steps away along the whole line.
            let shift = other_phases.map_or(0, |o| (usize::from(o[y]) + 12 - phase) % 12);
            let table: &HalfTable = &self.blends[shift];
            let half = |phase: usize, pixel: u16| table[phase][usize::from(pixel & 0x1ff)];
            // For either output sample the window covers the whole current
            // dot plus the adjacent four samples on its left or right.
            let mut left = half((phase + 8) % 12, row[0]);
            let mut first = half(phase, row[0]);
            for (x, pair) in rgba.as_chunks_mut::<8>().0.iter_mut().enumerate() {
                let second = half((phase + 4) % 12, row[x]);
                phase = (phase + 8) % 12;
                let right = half(phase, row[(x + 1).min(WIDTH - 1)]);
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merged_fields_give_both_frames_of_a_pair_the_same_picture() {
        let frame: Vec<u16> = (0..WIDTH * HEIGHT)
            .map(|i| ((i * 211 + i / 7) & 511) as u16)
            .collect();
        // The two alternating phase patterns of a frame pair with rendering on.
        let even: [u8; HEIGHT] = std::array::from_fn(|y| (y % 3 * 4) as u8);
        let odd = even.map(|p| (p + 8) % 12);
        let filter = NtscFilter::new();
        let (mut a, mut b, mut single_a, mut single_b) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        filter.render_merged(&frame, &even, &odd, &mut a);
        filter.render_merged(&frame, &odd, &even, &mut b);
        filter.render(&frame, &even, &mut single_a);
        filter.render(&frame, &odd, &mut single_b);
        assert!(single_a != single_b, "single fields differ (the flicker)");
        assert!(a == b, "merged frames are identical");
        // The blend sits between the two fields.
        for i in (0..a.len()).filter(|i| i % 4 != 3) {
            let (lo, hi) = (single_a[i].min(single_b[i]), single_a[i].max(single_b[i]));
            assert!(a[i].saturating_add(1) >= lo && a[i] <= hi.saturating_add(1), "byte {i}");
        }
        // Merging a frame with its own phases is the single-field picture.
        filter.render_merged(&frame, &even, &even, &mut b);
        assert!(b == single_a);
    }

    #[test]
    fn rgb_pictures_are_not_decoded() {
        let mut frame = vec![0x230u16; WIDTH * HEIGHT];
        frame[WIDTH * HEIGHT - 1] = 0x216 | 4 << 6;
        let mut rgba = Vec::new();
        NtscFilter::new().render(&frame, &[0; HEIGHT], &mut rgba);
        assert_eq!(rgba.len(), OUTPUT_WIDTH * HEIGHT * 4);
        let (white, last) = rgba.split_at(rgba.len() - 8);
        assert!(white.iter().all(|&byte| byte == 255));
        assert_eq!(last, [255, 0, 255, 255, 255, 0, 255, 255]);
    }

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
