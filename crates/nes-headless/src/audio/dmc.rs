//! blargg's hardware waveforms and test programs: https://www.slack.net/~ant/nes-emu/dmc/
//! See docs/dmc-tests.md for the binary identities, timing derivations and limits.

use super::{record, testrom, Path, Script, Status, TestResult};

const RATE: u32 = 1_789_773; // NTSC, approximately one PCM sample per CPU cycle
const BIT: i32 = 428; // $4010 rate 0
const DELAY: i32 = 250 * 179 + 11; // JSR ms_delay with A = 250

pub fn run(path: &Path, frames: u32, case: &str, pal: bool) -> TestResult {
    let mut res = TestResult::new(path, "audio-dmc");
    let mut nes = match testrom::open(path, pal) {
        Ok(nes) => nes,
        Err(e) => {
            res.status = Status::Error(e);
            return res;
        }
    };
    // Input identity only. The two status ROMs have similar audio but different code.
    let crc = nes.rom_crc32();
    if nes.region != nes_core::Region::Ntsc
        || !matches!(
            (case, crc),
            ("buffer_retained", 0xe7fd25b2)
                | ("latency", 0x54fff62e)
                | ("status", 0xe96d9ee2)
                | ("status_irq", 0xb6b19c9d)
        )
    {
        res.status = Status::Error(format!(
            "unexpected DMC test {case}, expected NTSC; input CRC {crc:08X}"
        ));
        return res;
    }
    res.frames = frames.min(5);
    let pcm = record(&mut nes, RATE, res.frames, &Script::default());
    if nes.jammed {
        res.status = Status::Jammed;
        return res;
    }
    match measure(case, &pcm) {
        Ok(summary) => {
            res.status = Status::Pass;
            res.text = summary;
        }
        Err(reason) => {
            res.status = Status::Fail(1);
            res.text = reason;
        }
    }
    res
}

#[derive(Clone, Copy, Debug)]
struct Edge {
    t: i32,
    step: f32,
}

// Cancel the 14 kHz one-pole decay before differencing: otherwise a large DAC
// write masks the adjacent bit. The remaining 37 Hz drift is tiny per cycle.
// Box integration and the filter numerator spread one change over 2-3 samples.
fn edges(pcm: &[f32]) -> Vec<Edge> {
    let k = (std::f32::consts::PI * 14_000.0 / RATE as f32).tan();
    let pole = (1.0 - k) / (1.0 + k);
    let mut out: Vec<Edge> = Vec::new();
    for (i, w) in pcm.windows(3).enumerate() {
        let step = ((w[2] - w[1]) - pole * (w[1] - w[0])) / (1.0 - pole);
        if step.abs() < 0.0001 {
            continue;
        }
        let t = i as i32 + 2;
        if let Some(last) = out.last_mut() {
            if t - last.t <= 2 {
                last.step += step;
                continue;
            }
        }
        out.push(Edge { t, step });
    }
    out
}

fn measure(case: &str, pcm: &[f32]) -> Result<String, String> {
    if pcm.len() < 144_000 || pcm.iter().any(|s| !s.is_finite()) {
        return Err("incomplete or non-finite PCM".into());
    }
    let mut events = edges(pcm);
    let Some(&init) = events.first() else {
        return Err("no DAC activity".into());
    };
    if init.t > 200 || !(0.12..0.26).contains(&init.step) {
        return Err(format!("missing initial DAC 0 -> 32: {init:?}"));
    }
    // Express changes in units of a two-level step near DAC 32 (nonlinear TND).
    for e in &mut events {
        e.t -= init.t;
        e.step *= 18.0 / init.step;
    }
    let e = &events[1..];
    match case {
        "buffer_retained" => {
            // Ignore the unrelated pulse tone after the second delay.
            let bits = &e[..e.partition_point(|v| v.t < 2 * DELAY)];
            check_bits(bits, 8, DELAY)?;
            Ok(format!(
                "8 alternating bits; first at +{} cycles from initial DAC write",
                bits[0].t
            ))
        }
        "status" | "status_irq" => {
            // Both programs restore DAC 32 before the final pulse. The IRQ
            // version waits two fixed delays; polling waits one after the mark.
            let Some((n, restore)) = e.iter().enumerate().find(|(_, v)| v.step > 10.0) else {
                return Err("missing DAC restore".into());
            };
            if n != 137 || (restore.step - 18.0).abs() > 2.0 || (e[120].step + 18.0).abs() > 2.0 {
                return Err(format!(
                    "expected 120 bits, DAC drop, 16 bits before restore; got {n} edges"
                ));
            }
            let lag = e[120].t - e[119].t;
            let (window, end) = if case == "status" {
                (8..=22, e[120].t + DELAY)
            } else {
                (21..=36, 3 * DELAY)
            };
            if !window.contains(&lag) || (restore.t - end).abs() > 256 {
                return Err(format!("{case}: mark lag {lag}, restore at {} cycles", restore.t));
            }
            let mut bits = e[..n].to_vec();
            bits.remove(120);
            check_bits(&bits, 136, DELAY)?;
            Ok(format!(
                "{case}: DAC drop {lag} cycles after bit 120; 16 more bits; restore at {}",
                restore.t
            ))
        }
        "latency" => latency(&e[..e.partition_point(|v| v.t < 3 * DELAY)]),
        _ => Err(format!("unknown DMC test {case}")),
    }
}

// No template from a recorded run: $55 is LSB first (+2, -2, ...).
fn check_bits(bits: &[Edge], count: usize, start: i32) -> Result<(), String> {
    if bits.is_empty() || bits.len() != count {
        return Err(format!("expected {count} DMC bits, got {}", bits.len()));
    }
    let onset = bits[0].t - start;
    if !(BIT..=9 * BIT + 64).contains(&onset) {
        return Err(format!("first bit after {onset} cycles"));
    }
    for (i, bit) in bits.iter().enumerate() {
        let expected = if i % 2 == 0 { 1.0 } else { -1.0 };
        if (bit.step - expected).abs() > 0.40 || (bit.t - bits[0].t - i as i32 * BIT).abs() > 4 {
            return Err(format!("bad polarity, size or timing at bit {}: {bit:?}", i + 1));
        }
    }
    Ok(())
}

fn latency(events: &[Edge]) -> Result<String, String> {
    let marks: Vec<_> = events.iter().enumerate().filter(|(_, e)| e.step.abs() > 1.5).collect();
    if marks.len() != 8 {
        return Err(format!("expected four start/stop pairs, got {} marks", marks.len()));
    }
    let mut phase = None;
    let mut details = Vec::new();
    let mut rise = 2.0;
    for i in 0..4 {
        let (a, start) = marks[2 * i];
        let (b, stop) = marks[2 * i + 1];
        let end = marks.get(2 * i + 2).map_or(events.len(), |m| m.0);
        // An odd number of bits before the stop leaves DAC 38 instead
        // of 36. Resetting to 32 costs an extra step, recovered next start.
        let drop = if (b - a - 1) % 2 == 0 { 2.0 } else { 3.0 };
        let prev = if i == 0 { DELAY } else { marks[2 * i - 1].1.t };
        let gap = if i == 0 { 0 } else { 43 * 179 + 30 };
        if (i == 0 && a != 0)
            || (start.t - prev - gap).abs() > 64
            || (stop.t - start.t - (22 * 179 + 25)).abs() > 24
            || (start.step - rise).abs() > 0.45
            || (stop.step + drop).abs() > 0.45
        {
            return Err(format!("bad marker pair {}: {start:?}, {stop:?}", i + 1));
        }
        rise = drop;
        let mut bits = events[a + 1..end].to_vec();
        bits.remove(b - a - 1);
        let tail = bits.last().map_or(0, |e| e.t - stop.t);
        if !matches!(bits.len(), 16 | 24) || !(8 * BIT - 8..=16 * BIT + 16).contains(&tail) {
            return Err(format!("burst {}: {} bits, tail {tail} cycles", i + 1, bits.len()));
        }
        check_bits(&bits, bits.len(), start.t)?;
        let delta = bits[0].t - *phase.get_or_insert(bits[0].t);
        let rem = delta % (8 * BIT);
        if rem.min(8 * BIT - rem) > 4 {
            return Err(format!("burst {} left the free-running byte clock", i + 1));
        }
        details.push(format!(
            "{} bits, onset {}, tail {}",
            bits.len(),
            bits[0].t - start.t,
            tail
        ));
    }
    Ok(format!("cycles: {}", details.join("; ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    // Artificial steps, smoothed with an exponential RC (no NES, resampler or ROM).
    fn signal(events: &[(i32, f32)]) -> Vec<f32> {
        let mut pcm = vec![0.0; 146_000];
        pcm[50] = 0.18;
        for &(t, step) in events {
            pcm[50 + t as usize] += 0.01 * step;
        }
        let alpha = 1.0 - (-std::f32::consts::TAU * 14_000.0 / RATE as f32).exp();
        let (mut level, mut out) = (0.0, 0.0);
        for s in &mut pcm {
            level += *s;
            out += alpha * (level - out);
            *s = out;
        }
        pcm
    }

    fn toggles(first: i32, count: i32) -> Vec<(i32, f32)> {
        (0..count)
            .map(|i| (first + i * 428, if i % 2 == 0 { 1.0 } else { -1.0 }))
            .collect()
    }

    #[test]
    fn no_verdict_from_silence_or_a_startup_click() {
        let mut pcm = signal(&[]);
        for case in ["status", "status_irq", "latency", "buffer_retained"] {
            assert!(measure(case, &pcm).is_err());
            assert!(measure(case, &[]).is_err());
            assert!(measure(case, &vec![0.0; 146_000]).is_err());
        }
        pcm[200] = f32::NAN;
        assert!(measure("buffer_retained", &pcm).is_err());
    }

    #[test]
    fn retained_means_exactly_one_byte_at_the_right_rate() {
        let ok = |e: &[_]| measure("buffer_retained", &signal(e)).is_ok();
        let mut bits = toggles(46_000, 16);
        assert!(ok(&bits[..8]));
        assert!(!ok(&bits[..7]));
        assert!(!ok(&bits));
        bits[2].1 = -1.0;
        assert!(!ok(&bits[..8]));
        bits[2].1 = 1.0;
        bits[2].0 += 30;
        assert!(!ok(&bits[..8]));
    }

    #[test]
    fn status_requires_the_mark_at_byte_fifteen_and_the_complete_tail() {
        for (case, lag) in [("status", 15), ("status_irq", 25)] {
            let mut bits = toggles(46_000, 136);
            let mark = bits[119].0 + lag;
            let restore = if case == "status" { mark + 44_800 } else { 134_400 };
            bits.push((restore, 18.0));
            assert!(measure(case, &signal(&bits)).is_err());
            bits.push((mark, -18.0));
            assert!(measure(case, &signal(&bits)).is_ok());
            let other = if case == "status" { "status_irq" } else { "status" };
            assert!(measure(other, &signal(&bits)).is_err());
            for shift in [-8 * 428, -428, 428, 8 * 428] {
                bits[137].0 = mark + shift;
                assert!(measure(case, &signal(&bits)).is_err());
            }
            bits[137].0 = mark;
            bits.remove(135);
            assert!(measure(case, &signal(&bits)).is_err());
        }
    }

    #[test]
    fn latency_checks_all_four_bursts_and_the_shared_clock() {
        // Independent phase, with a 24-bit fourth burst. A reset clock
        // could get every individual burst right but move it off this grid.
        let mut e = Vec::new();
        let mut rise = 2.0;
        for (i, onset) in [1500, 3499, 2074, 649].into_iter().enumerate() {
            let start = 44_780 + i as i32 * 11_697;
            let stop = start + 3970;
            let bits = toggles(start + onset, if i == 3 { 24 } else { 16 });
            let drop = if bits.iter().filter(|b| b.0 < stop).count() % 2 == 1 {
                3.0
            } else {
                2.0
            };
            e.extend([(start, rise), (stop, -drop)]);
            e.extend(bits);
            rise = drop;
        }
        assert!(measure("latency", &signal(&e)).is_ok());
        assert!(measure("latency", &signal(&e[..54])).is_err());
        assert!(measure("latency", &signal(&e[..e.len() - 8])).is_err());
        for bit in &mut e[56..] {
            bit.0 += 64;
        }
        assert!(measure("latency", &signal(&e)).unwrap_err().contains("clock"));
    }

    #[test]
    fn both_lists_score_each_dmc_case_once() {
        for name in ["suite", "tasvideos"] {
            let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../tests/{name}.txt"));
            let entries = crate::suite::parse(&path).unwrap();
            for case in ["latency", "status", "status_irq", "buffer_retained"] {
                let mut rows = entries
                    .iter()
                    .filter(|e| e.path.ends_with(format!("dmc_tests/{case}.nes")));
                let e = rows.next().unwrap();
                assert!(rows.next().is_none());
                assert!(e.category == crate::suite::Category::Scored && !e.pal && e.frames >= 5);
                assert!(matches!(&e.grader, crate::suite::Grader::Dmc(c) if c==case));
            }
        }
    }
}
