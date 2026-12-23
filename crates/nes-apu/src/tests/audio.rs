use super::*;

#[test]
fn mixer_combines_nonlinear_dac_groups() {
    let mut apu = Apu::new(Region::Ntsc);
    // At power-on the triangle DAC idles at 15 (sequencer step 0).
    let tnd = |t: f32, n: f32, d: f32| {
        let x = t / 8227.0 + n / 12241.0 + d / 22638.0;
        159.79 * x / (1.0 + 100.0 * x)
    };
    assert!((apu.output() - tnd(15.0, 0.0, 0.0)).abs() < 1e-6);
    apu.write(0x4011, 0xff);
    let dmc = tnd(15.0, 0.0, 127.0);
    assert!((apu.output() - dmc).abs() < 1e-6);
    apu.write(0x4015, 3);
    for base in [0x4000, 0x4004] {
        apu.write(base, 0xdf);
        apu.write(base + 2, 8);
        apu.write(base + 3, 0);
    }
    apu.clock();
    let pulse = 95.88 / (8128.0 / 30.0 + 100.0);
    assert!((apu.output() - (pulse + dmc)).abs() < 1e-6);
}

#[test]
fn one_second_at_48_khz_and_dc_rejection() {
    for rate in [NTSC_CPU_HZ, PAL_CPU_HZ, DENDY_CPU_HZ, 1_800_000.0] {
        let mut resampler = AudioResampler::new(rate, 48000);
        let mut out = vec![-7.0];
        // First whole input cycle at or after the one-second boundary.
        for _ in 0..rate.ceil() as usize {
            resampler.push(0.75);
        }
        resampler.drain(&mut out);
        assert_eq!(out.len(), 48001);
        assert_eq!(out[0], -7.0);
        // The high-pass is primed from the first output, so a constant (power-on) DC
        // level produces silence instead of a click.
        assert!(out[1].abs() < 1e-6);
        assert!(out.iter().all(|x| x.is_finite()));
        assert!(out.last().unwrap().abs() < 1e-6);
        resampler.drain(&mut out);
        assert_eq!(out.len(), 48001);
    }
}

#[test]
fn fractional_box_integration_and_rate_change_preserve_partial_bins() {
    // Exercise the box integrator independently of the new step filter.
    // Five samples span two output bins. The third sample straddles the
    // boundary, contributing to each bin with half its original duration.
    let mut actual = AudioResampler::new(120000.0, 48000);
    for x in [0.0, 0.0, 1.0, 0.0, 0.0] {
        actual.push_box(x);
    }
    // One old input cycle (40% of a bin), then three new ones (20% each).
    actual.push_box(1.0);
    actual.set_input_rate(240000.0);
    for _ in 0..3 {
        actual.push_box(0.0);
    }
    let mut reference = AudioResampler::new(48000.0, 48000);
    for x in [0.2, 0.2, 0.4] {
        reference.push(x);
    }
    let (mut got, mut want) = (Vec::new(), Vec::new());
    actual.drain(&mut got);
    reference.drain(&mut want);
    assert_eq!(got.len(), 3);
    for (x, y) in got.iter().zip(want) {
        assert!((x - y).abs() < 1e-7);
    }
}

#[test]
fn filters_have_the_requested_host_rate_response() {
    let rate = 48000.0;
    for freq in [37.0, 440.0, 14000.0] {
        let mut resampler = AudioResampler::new(rate, rate as u32);
        for i in 0..48000 {
            resampler.push((std::f64::consts::TAU * freq * i as f64 / rate).sin() as f32);
        }
        let mut out = Vec::new();
        resampler.drain(&mut out);
        let power: f64 = out[24000..].iter().map(|&s| f64::from(s).powi(2)).sum();
        let gain = (2.0 * power / 24000.0).sqrt();
        // Evaluate the analog responses (37 Hz high-pass, 14 kHz low-pass; see the
        // calibration note in resampler.rs) at the bilinear-warped frequency.
        let warp = |f: f64| (std::f64::consts::PI * f / rate).tan();
        let w = warp(freq);
        let hp = |f| w / w.hypot(warp(f));
        let lp = |f| warp(f) / w.hypot(warp(f));
        assert!((gain - hp(37.0) * lp(14000.0)).abs() < 1e-5);
    }
}

#[test]
fn bandlimit_keeps_passband_and_rejects_unrelated_ultrasonic_tones() {
    // Exercise the mixer input directly, including a tone just above Nyquist.
    for rate in [44_100, 48_000] {
        let fs = f64::from(rate);
        for hz in [
            400.0,
            8000.0,
            14_000.0,
            0.51 * fs,
            0.87 * fs,
            1.2 * fs,
            3.8 * fs,
        ] {
            let mut r = AudioResampler::new(NTSC_CPU_HZ, rate);
            for i in 0..180_000 {
                let angle = std::f64::consts::TAU * hz * i as f64 / NTSC_CPU_HZ;
                r.push(angle.sin() as f32);
            }
            let mut pcm = Vec::new();
            r.drain(&mut pcm);
            let steady = &pcm[pcm.len() / 2..];
            let gain = (2.0 * steady.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>()
                / steady.len() as f64)
                .sqrt();
            if hz < fs / 2.0 {
                let warp = |f: f64| (std::f64::consts::PI * f / fs).tan();
                let w = warp(hz);
                let expected = w / w.hypot(warp(37.0)) * warp(14000.0) / w.hypot(warp(14000.0));
                assert!((gain - expected).abs() < 0.01, "{rate}, {hz} Hz: {gain}");
            } else {
                assert!(gain < 0.001, "{rate}, {hz} Hz: {gain}");
            }
        }
    }
}

#[test]
fn changed_input_clock_preserves_edge_phase_and_tails() {
    // Doubling ticks and doubling the clock at a partial bin must not
    // change the output, including a still-active step response.
    let mut baseline = AudioResampler::new(1_800_000.0, 48000);
    let mut changed = AudioResampler::new(1_800_000.0, 48000);
    for i in 0..4000 {
        if i == 111 {
            changed.set_input_rate(3_600_000.0);
        }
        let x = if (57..1900).contains(&i) { 0.5 } else { 0.1 };
        baseline.push(x);
        changed.push(x);
        if i >= 111 {
            changed.push(x);
        }
    }
    let (mut a, mut b) = (Vec::new(), Vec::new());
    baseline.drain(&mut a);
    changed.drain(&mut b);
    assert_eq!(a.len(), 106);
    assert_eq!(a, b);
}
