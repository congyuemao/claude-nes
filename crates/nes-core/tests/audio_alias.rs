//! Synthetic NROM, no external games or recordings. Exercise CPU -> APU -> PCM.
use nes_core::{Nes, Region};

fn triangle(period: u8, region: Region, rate: u32) -> Nes {
    let mut rom = vec![0; 16 + 16384];
    rom[..5].copy_from_slice(b"NES\x1a\x01");
    let program = [
        0x78, // SEI
        0xa9, 4, 0x8d, 0x15, 0x40, // enable triangle
        0xa9, 0xff, 0x8d, 8, 0x40, // hold length and linear counters
        0xa9, period, 0x8d, 0x0a, 0x40, 0xa9, 0x18, 0x8d, 0x0b, 0x40, 0x4c, 0x15,
        0xc0, // JMP $C015
    ];
    rom[16..16 + program.len()].copy_from_slice(&program);
    rom[16 + 0x3ffd] = 0xc0;
    let mut nes = Nes::from_rom(&rom).unwrap();
    nes.set_region(region);
    nes.enable_audio(rate);
    nes
}

fn capture(nes: &mut Nes, frames: usize) -> Vec<f32> {
    let mut samples = Vec::new();
    for _ in 0..frames {
        nes.run_frame();
        nes.take_audio(&mut samples);
    }
    samples
}

// Project onto the predicted frequency, using a Hann window and coherent gain.
fn peak(samples: &[f32], rate: u32, hz: f64) -> f64 {
    let (mut re, mut im) = (0.0, 0.0);
    for (i, &x) in samples.iter().enumerate() {
        let angle = std::f64::consts::TAU * i as f64;
        let window = 0.5 - 0.5 * (angle / samples.len() as f64).cos();
        let (s, c) = (angle * hz / rate as f64).sin_cos();
        re += f64::from(x) * window * c;
        im += f64::from(x) * window * s;
    }
    4.0 * re.hypot(im) / samples.len() as f64
}

#[test]
fn ultrasonic_triangle_does_not_fold_into_playback() {
    let mut failures = Vec::new();
    for (region, rate) in [
        (Region::Ntsc, 44_100),
        (Region::Ntsc, 48_000),
        (Region::Ntsc, 96_000),
        (Region::Ntsc, 192_000),
        (Region::Pal, 48_000),
        (Region::Dendy, 44_100),
    ] {
        for period in [0, 55] {
            let pcm = capture(&mut triangle(period, region, rate), 75);
            let steady = &pcm[pcm.len() - rate as usize..];
            let source = region.cpu_hz() / (32.0 * (f64::from(period) + 1.0));
            let fs = f64::from(rate);
            let target = (source - (source / fs).round() * fs).abs();
            let amp = peak(steady, rate, target);
            let rms = (steady.iter().map(|&x| f64::from(x).powi(2)).sum::<f64>() / fs).sqrt();
            println!("{region:?} {rate} timer={period} source={source:.2}Hz target={target:.2}Hz peak={:.2}dBFS rms={:.2}dBFS",20.0*amp.log10(),20.0*rms.log10());
            let good = if period == 55 {
                (0.09..0.12).contains(&amp)
            } else if source < fs / 2.0 {
                // The real ultrasonic signal must still exist at 192 kHz.
                (0.005..0.05).contains(&amp)
            } else {
                // -80 dBFS at the fold and across the entire steady output.
                amp < 1e-4 && rms < 1e-4
            };
            if !good {
                failures.push((region, rate, period, amp, rms));
            }
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
}

#[test]
fn mid_frame_audio_replay_keeps_in_flight_steps() {
    let mut nes = triangle(55, Region::Ntsc, 48_000);
    nes.run_cycles(76_543);
    nes.take_audio(&mut Vec::new());
    let saved = nes.save_state();
    let expected = capture(&mut nes, 3);
    assert!(expected.iter().any(|v| v.abs() > 0.05));
    let mut other = triangle(55, Region::Ntsc, 48_000);
    other.load_state(&saved).unwrap();
    assert_eq!(capture(&mut other, 3), expected);
    assert_eq!(other.save_state(), nes.save_state());
}

#[test]
fn legacy_audio_states_still_load() {
    // A v4 audio block ends in primed, Some(previous), 32 f64 corrections.
    // Reconstruct the v3 and v2 layouts without a binary fixture.
    let mut nes = triangle(55, Region::Ntsc, 48_000);
    nes.run_cycles(76_543);
    let state = nes.save_state();
    let expected = nes.cpu_state();
    let audio_end = state.len() - 4 - nes_core::HEIGHT;
    let old_end = audio_end - (1 + 1 + 8 + 32 * 8);
    assert_eq!(&state[old_end..old_end + 2], &[1, 1]);
    for version in [2u32, 3] {
        let mut legacy = state[..old_end].to_vec();
        legacy[4..8].copy_from_slice(&version.to_le_bytes());
        if version == 3 {
            legacy.extend_from_slice(&state[audio_end..state.len() - 4]);
        }
        let mut crc = nes_cart::rom::Crc32::new();
        crc.update(&legacy[12..]);
        legacy.extend_from_slice(&crc.finish().to_le_bytes());
        let mut fresh = triangle(55, Region::Ntsc, 48_000);
        fresh.load_state(&legacy).unwrap();
        assert_eq!(fresh.cpu_state(), expected);
        let pcm = capture(&mut fresh, 4);
        assert!(pcm.iter().all(|x| x.is_finite()));
        assert!(pcm.iter().any(|x| x.abs() > 0.05));
    }
}
