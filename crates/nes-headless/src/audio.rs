//! Audio: graded audio test ROMs and the `audio` recording command.

pub mod dmc;
pub mod noise;

use std::path::Path;
use std::process::ExitCode;

use nes_core::Nes;

use crate::script::Script;
use crate::testrom::{self, Status, TestResult};

/// Run `frames` frames with the script applied and collect mono samples.
fn record(nes: &mut Nes, rate: u32, frames: u32, script: &Script) -> Vec<f32> {
    nes.enable_audio(rate);
    script.connect_devices(nes);
    let mut samples = Vec::new();
    for frame in 0..frames {
        script.apply(nes, frame);
        nes.run_frame();
        nes.take_audio(&mut samples);
    }
    samples
}

/// RMS of each `window`-sample block.
fn rms_envelope(samples: &[f32], window: usize) -> Vec<f64> {
    samples
        .chunks(window)
        .map(|w| (w.iter().map(|&s| f64::from(s).powi(2)).sum::<f64>() / w.len() as f64).sqrt())
        .collect()
}

/// tepples' volume_tests: after pressing A the ROM plays 12 tones (square 1 at
/// four duties, both squares, triangle, two noise modes, a DMC DAC square)
/// three times. Each tone's level is measured as a robust peak-to-peak value
/// (95th - 5th percentile of its middle 60%), normalised by tone 3, and
/// compared with levels measured the same way from the hardware recording
/// shipped with the test (recordings/nes-001.ogg). See docs/sound-levels.md.
pub fn run_volume_test(path: &Path, frames: u32, reference: &Path) -> TestResult {
    let mut res = TestResult::new(path, "audio-vs-hw");
    res.frames = frames;
    let refs = match read_levels(reference) {
        Ok(refs) => refs,
        Err(e) => {
            res.status = Status::Error(format!("{}: {e}", reference.display()));
            return res;
        }
    };
    let mut nes = match testrom::open(path, false) {
        Ok(nes) => nes,
        Err(e) => {
            res.status = Status::Error(e);
            return res;
        }
    };
    const RATE: usize = 44_100;
    let d = record(&mut nes, RATE as u32, frames, &Script::parse("60=A;66=").unwrap());
    if nes.jammed {
        res.status = Status::Jammed;
        return res;
    }
    let win = RATE / 100;
    let env = rms_envelope(&d, win);
    let thr = (env.iter().cloned().fold(0.0, f64::max) * 0.03).max(1e-4);
    // Tones: runs of at least 150 ms above the threshold.
    let mut segs = Vec::new();
    let mut i = 0;
    while i < env.len() {
        if env[i] > thr {
            let mut j = i;
            while j < env.len() && env[j] > thr {
                j += 1;
            }
            if j - i >= 15 {
                segs.push((i * win, j * win));
            }
            i = j;
        } else {
            i += 1;
        }
    }
    let amp = |a: usize, b: usize| {
        let x = &d[a..b.min(d.len())];
        let m = x.len() / 5;
        let mut v: Vec<f64> = x[m..x.len() - m].iter().map(|&s| f64::from(s)).collect();
        v.sort_by(|p, q| p.partial_cmp(q).unwrap());
        let pct = |p: f64| v[((v.len() - 1) as f64 * p).round() as usize];
        pct(0.95) - pct(0.05)
    };
    if segs.len() != 36 {
        res.status = Status::Fail(2);
        res.text = format!("found {} tone segments (expected 36)", segs.len());
        return res;
    }
    let amps: Vec<f64> = segs.iter().map(|&(a, b)| amp(a, b)).collect();
    let (good, text) = compare_levels(&amps, &refs);
    res.text = text;
    res.status = if good { Status::Pass } else { Status::Fail(1) };
    res
}

/// One level per line, with comments after `#`.
fn read_levels(path: &Path) -> Result<Vec<f64>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let values = text.lines().map(|l| l.split('#').next().unwrap_or_default().trim()).filter(|v| !v.is_empty());
    let levels: Vec<f64> = values.map(|v| v.parse().map_err(|_| format!("bad level {v}"))).collect::<Result<_, _>>()?;
    match levels.len() {
        36 if levels.iter().all(|&l| l > 0.0 && l.is_finite()) => Ok(levels),
        n => Err(format!("{n} levels, expected 36 above zero")),
    }
}

/// The 12 tones of each pass, and the channel each belongs to.
const TONES: [(&str, usize); 12] = [
    ("square 12%", 0),
    ("square 25%", 0),
    ("square 50%", 0),
    ("square 75%", 0),
    ("two squares 12%", 0),
    ("two squares 25%", 0),
    ("two squares 50%", 0),
    ("two squares 75%", 0),
    ("triangle", 1),
    ("long noise", 2),
    ("short noise", 3),
    ("DMC", 4),
];
const CHANNELS: [&str; 5] = ["squares", "triangle", "long noise", "short noise", "DMC"];
const SHORT_NOISE: usize = 3;

/// Compare 36 levels, each relative to tone 3 of its own list. Limits: 6% on
/// average, 20% for each tone. The short noise only counts for the average: it
/// repeats one of 353 patterns, whichever the shift register happens to be in,
/// and these differ by far more.
fn compare_levels(amps: &[f64], refs: &[f64]) -> (bool, String) {
    let errors: Vec<f64> = amps.iter().zip(refs).map(|(a, r)| (a / amps[2] / (r / refs[2])).ln()).collect();
    let percent = |log: f64| (log.exp() - 1.0) * 100.0;
    let channel = |k: usize| TONES[k % 12].1;
    let summary = |picked: &dyn Fn(usize) -> bool| {
        let picked: Vec<usize> = (0..errors.len()).filter(|&k| picked(k)).collect();
        let mean = picked.iter().map(|&k| errors[k].abs()).sum::<f64>() / picked.len() as f64;
        let worst = picked.into_iter().max_by(|&a, &b| errors[a].abs().total_cmp(&errors[b].abs())).unwrap_or(0);
        (percent(mean), percent(errors[worst].abs()), worst)
    };
    let (mean, largest, worst) = summary(&|_| true);
    let (_, limited, _) = summary(&|k| channel(k) != SHORT_NOISE);
    let mut text = format!(
        "mean level error vs NES-001 recording {mean:.1}% (limit 6%), largest {largest:.1}% in {} of pass {}, \
         {limited:.1}% without the short noise (limit 20%); mean/largest:",
        TONES[worst % 12].0,
        worst / 12 + 1
    );
    for (i, name) in CHANNELS.iter().enumerate() {
        let (mean, largest, _) = summary(&|k| channel(k) == i);
        text += &format!(" {name} {mean:.1}/{largest:.1}%{}", if i < 4 { "," } else { "" });
    }
    for (pass, errors) in errors.chunks(12).enumerate() {
        let errors: Vec<String> = errors.iter().map(|&e| format!("{:+.1}", percent(e))).collect();
        text += &format!("; pass {} %: {}", pass + 1, errors.join(" "));
    }
    (mean < 6.0 && limited < 20.0, text)
}

/// blargg's apu_mixer tests beep, play a channel's tone together with the
/// inverse waveform on the DMC DAC, then beep again. With correct relative
/// volumes and non-linear mixing the middle part cancels to near silence. We
/// measure the loudest 100 ms window between the beeps and require it to stay
/// below 10% of the beep level.
pub fn run_apu_mixer(path: &Path, frames: u32) -> TestResult {
    let mut res = TestResult::new(path, "audio");
    res.frames = frames;
    let mut nes = match testrom::open(path, false) {
        Ok(nes) => nes,
        Err(e) => {
            res.status = Status::Error(e);
            return res;
        }
    };
    let rms = rms_envelope(&record(&mut nes, 48_000, frames, &Script::default()), 4800);
    if nes.jammed {
        res.status = Status::Jammed;
        return res;
    }
    // Input identity only, as for the DMC tests: much else is quiet between two loud moments.
    let crc = nes.rom_crc32();
    // The time from beep to beep, in windows. The programs play a fixed sequence.
    let length = match crc {
        0xb924_6cb7 => 118, // square
        0xf462_d558 => 58,  // triangle
        0x7097_d6f6 => 77,  // dmc
        _ => {
            res.status = Status::Error(format!("not square, triangle or dmc of apu_mixer; input CRC {crc:08X}"));
            return res;
        }
    };
    (res.status, res.text) = cancellation(&rms, length);
    res
}

/// The verdict on the loudness of a mixer test in windows of 100 ms, with
/// `length` windows from the first beep to the second. Both have to be where
/// they belong: a tone that does not cancel is loud too, and must not pass for
/// the second beep, nor may anything before that go unmeasured.
fn cancellation(rms: &[f64], length: usize) -> (Status, String) {
    const BEEP: f64 = 0.04;
    // How long a beep is, and how far one can be off.
    const BEEP_LENGTH: usize = 4;
    const SLACK: usize = 3;
    if rms.iter().any(|level| !level.is_finite()) {
        return (Status::Fail(2), "the sound has values that are no numbers".into());
    }
    // Ignore the first 0.5 s: program start-up writes (e.g. the DMC DAC) cause a DC step
    // that the output high-pass turns into a short transient.
    let starts = |i: &usize| rms.get(*i).is_some_and(|&level| level > BEEP) && rms[i - 1] <= BEEP;
    let Some(first) = (5..rms.len()).find(starts) else { return (Status::Fail(2), "no beep".into()) };
    // The last thing that begins there. All before it has to be quiet.
    let Some(second) = (first + length - SLACK..=first + length + SLACK).rev().find(starts) else {
        return (Status::Fail(2), format!("no second beep {:.1} s after the first", length as f64 / 10.0));
    };
    let loudest = |windows: &[f64]| windows.iter().cloned().fold(0.0, f64::max);
    let beep = loudest(&rms[first..first + BEEP_LENGTH]);
    let residual = loudest(&rms[first + BEEP_LENGTH + 1..second - 1]);
    let ratio = residual / beep;
    let text = format!("beep RMS {beep:.4}, max residual RMS {residual:.4} ({:.1}% of beep)", ratio * 100.0);
    (if ratio < 0.10 { Status::Pass } else { Status::Fail(1) }, text)
}

/// `audio <rom> <frames> [--input SCRIPT] [--wav out.wav]`: record 48 kHz mono,
/// print the RMS of each 100 ms window and overall statistics.
pub fn command(rom: &Path, frames: u32, script: &Script, wav: Option<&str>) -> ExitCode {
    let mut nes = match crate::open(rom) {
        Ok(nes) => nes,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    let samples = record(&mut nes, 48_000, frames, script);
    for (second, row) in rms_envelope(&samples, 4800).chunks(10).enumerate() {
        let values: Vec<String> = row.iter().map(|rms| format!("{rms:.3}")).collect();
        let label = if row.len() == 10 { format!("{:>5.1}s", (second + 1) as f32) } else { "  end".into() };
        println!("{label}  {}", values.join(" "));
    }
    let peak = samples.iter().fold(0f32, |m, s| m.max(s.abs()));
    let dc = samples.iter().map(|&s| f64::from(s)).sum::<f64>() / samples.len().max(1) as f64;
    let max_step = samples.windows(2).fold(0f32, |m, w| m.max((w[1] - w[0]).abs()));
    println!("samples={} peak={peak:.3} dc={dc:.4} max_step={max_step:.3}", samples.len());
    if let Some(out) = wav {
        if let Err(e) = std::fs::write(out, wav_file(&samples, 48_000)) {
            eprintln!("{out}: {e}");
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}

/// 16-bit mono PCM WAV.
fn wav_file(samples: &[f32], rate: u32) -> Vec<u8> {
    let len = (samples.len() * 2) as u32;
    let mut w = Vec::with_capacity(44 + samples.len() * 2);
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&(36 + len).to_le_bytes());
    w.extend_from_slice(b"WAVEfmt ");
    w.extend_from_slice(&16u32.to_le_bytes()); // fmt chunk size
    w.extend_from_slice(&1u16.to_le_bytes()); // PCM
    w.extend_from_slice(&1u16.to_le_bytes()); // mono
    w.extend_from_slice(&rate.to_le_bytes());
    w.extend_from_slice(&(rate * 2).to_le_bytes()); // bytes per second
    w.extend_from_slice(&2u16.to_le_bytes()); // block align
    w.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    w.extend_from_slice(b"data");
    w.extend_from_slice(&len.to_le_bytes());
    for s in samples {
        w.extend_from_slice(&((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    w
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reference() -> Vec<f64> {
        read_levels(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/volume_reference_nes001.txt")).unwrap()
    }

    #[test]
    fn a_tone_that_does_not_cancel_is_no_closing_beep() {
        // As square.nes sounds, in tenths of a second.
        let good = |length: usize| {
            let mut rms = vec![0.001; 300];
            rms[0] = 0.051;
            for beep in [36, 36 + length] {
                rms[beep..beep + 4].copy_from_slice(&[0.047, 0.073, 0.073, 0.058]);
            }
            rms[36 + length + 7] = 0.034;
            rms
        };
        let verdict = |rms: &[f64]| cancellation(rms, 118).0;
        assert_eq!(verdict(&good(118)), Status::Pass);
        assert_eq!([116, 120].map(|length| verdict(&good(length))), [Status::Pass, Status::Pass]);
        assert_eq!([100, 130].map(|length| verdict(&good(length))), [Status::Fail(2), Status::Fail(2)]);
        // Loud somewhere in between, for a moment, up to the beep, or in place of it.
        for loud in [50..51, 50..53, 90..153, 41..42, 152..153] {
            let mut rms = good(118);
            rms[loud.clone()].fill(0.08);
            assert_eq!(verdict(&rms), Status::Fail(1), "{loud:?}");
        }
        let mut rms = good(118);
        rms[100..153].fill(0.08);
        rms[153..].fill(0.0);
        assert_eq!(verdict(&rms), Status::Fail(2));
        rms = good(118);
        rms[60] = f64::NAN;
        assert_eq!(verdict(&rms), Status::Fail(2));
        for short in [&good(118)[..150], &good(118)[..30], &[]] {
            assert_eq!(verdict(short), Status::Fail(2));
        }
        assert_eq!(verdict(&[0.0; 300]), Status::Fail(2));
    }

    #[test]
    fn each_tone_must_be_near_the_recording() {
        let refs = reference();
        let louder: Vec<f64> = refs.iter().map(|r| r * 0.3).collect();
        let (good, text) = compare_levels(&louder, &refs);
        assert!(good && text.contains("recording 0.0%") && text.contains("largest 0.0%"), "{text}");
        for k in (0..36).filter(|k| k % 12 != 10) {
            for factor in [0.75, 1.25] {
                let mut amps = refs.clone();
                amps[k] *= factor;
                let (good, text) = compare_levels(&amps, &refs);
                assert!(!good, "tone {k}: {text}");
                if k != 2 {
                    let name = format!("in {} of pass {}", TONES[k % 12].0, k / 12 + 1);
                    assert!(text.contains(&name) && text.contains("recording 0."), "{text}");
                }
            }
        }
    }

    #[test]
    fn small_errors_everywhere_and_missing_levels_fail() {
        let refs = reference();
        let amps: Vec<f64> = refs.iter().enumerate().map(|(k, r)| if k == 2 { *r } else { r * 1.065 }).collect();
        assert!(!compare_levels(&amps, &refs).0);
        assert!(!compare_levels(&[0.0; 36], &refs).0);
        assert!(!compare_levels(&[f64::NAN; 36], &refs).0);
        // One pattern of the short noise or another does not decide alone.
        let mut amps = refs.clone();
        amps[22] *= 1.4;
        assert!(compare_levels(&amps, &refs).0);
        assert!(read_levels(Path::new("no such file")).is_err());
        assert!(read_levels(&Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml")).is_err());
    }
}
