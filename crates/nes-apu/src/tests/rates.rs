//! The same sound at every host rate the front ends may ask for: length, pitch,
//! level and noise, against the published mixer and the designed filters.
use super::*;
use std::f64::consts::{PI, TAU};

const RATES: [u32; 9] = [8_000, 11_025, 22_050, 44_100, 48_000, 96_000, 192_000, 384_000, 768_000];

/// Set the registers, then record so many cycles.
fn record(rate: u32, registers: &[(u16, u8)], cycles: usize) -> Vec<f32> {
    let mut apu = Apu::new(Region::Ntsc);
    let mut resampler = AudioResampler::new(NTSC_CPU_HZ, rate);
    for &(addr, value) in registers {
        apu.clock();
        apu.write(addr, value);
    }
    for _ in 0..cycles {
        apu.clock();
        resampler.push(apu.output());
    }
    let mut pcm = Vec::new();
    resampler.drain(&mut pcm);
    pcm
}

/// Amplitude and phase at the start of the component at `hz` (Hann window).
fn component(pcm: &[f32], rate: u32, hz: f64) -> (f64, f64) {
    let turn = TAU * hz / f64::from(rate);
    let (step_sin, step_cos) = turn.sin_cos();
    let (mut sin, mut cos) = (0.0, 1.0);
    let (mut re, mut im) = (0.0, 0.0);
    let window_step = TAU / pcm.len() as f64;
    let (window_sin, window_cos) = window_step.sin_cos();
    let (mut ws, mut wc) = (0.0, 1.0);
    for &x in pcm {
        let x = f64::from(x) * (0.5 - 0.5 * wc);
        re += x * cos;
        im -= x * sin;
        (sin, cos) = (sin * step_cos + cos * step_sin, cos * step_cos - sin * step_sin);
        (ws, wc) = (ws * window_cos + wc * window_sin, wc * window_cos - ws * window_sin);
    }
    (4.0 * re.hypot(im) / pcm.len() as f64, im.atan2(re))
}

/// Gain of the two output filters. The low-pass cannot reach 14 kHz at low rates.
fn designed(rate: u32, hz: f64) -> f64 {
    let warp = |hz: f64| (PI * (hz / f64::from(rate)).min(0.499)).tan();
    let w = warp(hz);
    w / w.hypot(warp(37.0)) * warp(14_000.0) / w.hypot(warp(14_000.0))
}

/// Below this the step filter leaves everything alone.
fn passes(rate: u32, hz: f64) -> bool {
    hz < 0.33 * f64::from(rate)
}

fn off_by_db(got: f64, want: f64) -> f64 {
    (20.0 * (got / want).log10()).abs()
}

const SQUARE: [(u16, u8); 5] = [(0x4015, 1), (0x4001, 8), (0x4000, 0xbf), (0x4002, 0x6f), (0x4003, 0)];
const NOISE: [(u16, u8); 4] = [(0x4015, 8), (0x400c, 0x3f), (0x400e, 0), (0x400f, 0)];
const SECOND: usize = 1_789_773;

#[test]
fn length_pitch_and_level_agree_at_every_rate() {
    let height = 95.88 * 15.0 / (8128.0 + 1500.0);
    let hz = NTSC_CPU_HZ / 1792.0;
    for rate in RATES {
        let pcm = record(rate, &SQUARE, SECOND + SECOND / 4);
        let expected = (SECOND + SECOND / 4) as f64 * f64::from(rate) / NTSC_CPU_HZ;
        assert_eq!(pcm.len(), expected as usize, "{rate}");
        assert!(pcm.iter().all(|s| s.is_finite() && s.abs() < 0.2), "{rate}");
        let settled = &pcm[rate as usize / 4..];
        for order in [1.0, 3.0, 5.0, 7.0, 9.0, 11.0, 13.0] {
            if passes(rate, order * hz) {
                let (got, _) = component(settled, rate, order * hz);
                let want = 2.0 * height / (PI * order) * designed(rate, order * hz);
                assert!(off_by_db(got, want) < 0.05, "{rate}, harmonic {order}: {got} instead of {want}");
            }
        }
        // The phase after 0.8 s shows a pitch error of 1 in a million.
        let tenth = rate as usize / 10;
        let later = 8 * tenth;
        let (_, start) = component(&settled[..tenth], rate, hz);
        let (_, end) = component(&settled[later..later + tenth], rate, hz);
        let turns = (end - start) / TAU - hz * later as f64 / f64::from(rate);
        let slip = (turns - turns.round()).abs();
        assert!(slip < 1e-6 * hz, "{rate}: {slip} turns");
    }
}

/// The long noise sequence repeats after 32,767 steps, and its spectrum is then
/// known exactly: lines of equal strength, height * sqrt(32768) / 32767.
#[test]
fn noise_has_the_spectrum_of_the_long_sequence_at_every_rate() {
    let height = 159.79 / (12241.0 / 15.0 + 100.0);
    let repeats = NTSC_CPU_HZ / (4.0 * 32767.0);
    for rate in RATES {
        // The triangle rests at 0, where it does not weigh on the noise.
        let pcm = record_silent_triangle(rate, SECOND + SECOND / 4);
        let settled = &pcm[rate as usize / 4..];
        for line in (40..1000).step_by(37) {
            let hz = f64::from(line) * repeats;
            if passes(rate, hz) {
                let (got, _) = component(settled, rate, hz);
                let want = height * 32768f64.sqrt() / 32767.0 * designed(rate, hz);
                assert!(off_by_db(got, want) < 0.05, "{rate}, {hz:.0} Hz: {got} instead of {want}");
            }
        }
    }
}

fn record_silent_triangle(rate: u32, cycles: usize) -> Vec<f32> {
    let mut apu = Apu::new(Region::Ntsc);
    apu.write(0x4015, 4);
    apu.write(0x4008, 0xff);
    apu.write(0x400a, 0xff);
    apu.write(0x400b, 0);
    while apu.triangle.output() != 0 {
        apu.clock();
    }
    for (addr, value) in NOISE {
        apu.write(addr, value);
        apu.clock();
    }
    let mut resampler = AudioResampler::new(NTSC_CPU_HZ, rate);
    for _ in 0..cycles {
        apu.clock();
        resampler.push(apu.output());
    }
    let mut pcm = Vec::new();
    resampler.drain(&mut pcm);
    pcm
}

#[test]
fn it_does_not_matter_how_often_samples_are_taken() {
    for rate in [22_050, 48_000, 192_000] {
        let whole = record(rate, &NOISE, 300_000);
        let mut apu = Apu::new(Region::Ntsc);
        let mut resampler = AudioResampler::new(NTSC_CPU_HZ, rate);
        for (addr, value) in NOISE {
            apu.clock();
            apu.write(addr, value);
        }
        let mut pieces = Vec::new();
        for cycle in 0..300_000u32 {
            apu.clock();
            resampler.push(apu.output());
            if cycle.wrapping_mul(2_654_435_769) >> 22 == 0 {
                resampler.drain(&mut pieces);
            }
        }
        resampler.drain(&mut pieces);
        assert!(pieces == whole, "{rate}");
    }
}

#[test]
fn a_long_recording_keeps_time_with_the_cpu() {
    for (region, rate) in [(Region::Ntsc, 44_100), (Region::Ntsc, 192_000), (Region::Pal, 48_000)] {
        let mut resampler = AudioResampler::new(region.cpu_hz(), rate);
        let mut pcm = Vec::new();
        let (mut cycles, mut samples) = (0u64, 0u64);
        for frame in 0..1200 {
            for _ in 0..29_780 {
                resampler.push(if frame % 2 == 0 { 0.1 } else { 0.0 });
            }
            cycles += 29_780;
            resampler.drain(&mut pcm);
            samples += pcm.len() as u64;
            pcm.clear();
            assert_eq!(samples, (cycles as f64 * f64::from(rate) / region.cpu_hz()) as u64, "{region:?} {rate}");
        }
    }
}
