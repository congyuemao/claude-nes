//! blargg's apu_mixer/noise.nes. The noise channel is switched on and off 1,000
//! times a second and the DMC DAC fills the gaps, so that noise fades in and out
//! but no tone is heard. See docs/noise-test.md for the program, the published
//! figures behind every limit, and what a pass does not prove.

use std::f64::consts::{PI, TAU};

use super::{testrom, Path, Status, TestResult};
use nes_core::{Nes, Region};

const CPU_HZ: f64 = 39_375_000.0 / 22.0; // NTSC

// The program. Both the beep and the switched noise repeat every 1,792 cycles.
const PERIOD: f64 = 1792.0;
const PERIOD_MS: f64 = PERIOD / CPU_HZ * 1000.0;
const HALF: usize = 896;
/// First part: volume 15 while the DAC level sweeps from 127 to 13, one step
/// every 60 periods. The noise is heard at the DAC level less 13.
const SWEEP: usize = 115;
const SWEEP_PERIODS: usize = 60;
/// Second part: volumes 15 to 0, and the DAC levels that fill their gaps.
const FILL: [u8; 16] = [13, 12, 11, 10, 9, 9, 8, 7, 6, 5, 4, 4, 3, 2, 1, 0];
/// The loop counts 700 down, but its closing branch only looks at the high byte.
const VOLUME_PERIODS: usize = 700 - 255;
/// Silence on either side of each beep, and the length of a beep.
const PAUSE_MS: f64 = 300.0;

// Limits, derived in docs/noise-test.md.
const TONE_LIMIT: f64 = 1.0; // DAC steps
const LEVEL_LIMIT: f64 = 1.5; // dB
const SWEEP_LIMIT: f64 = 0.6; // dB
const VOLUME_LIMIT: f64 = 0.5; // volumes
const TIME_LIMIT: f64 = 5.0; // ms

/// The published mixer (<https://www.nesdev.org/wiki/APU_Mixer>).
fn mixer(noise: f64, dmc: f64) -> f64 {
    let x = noise / 12241.0 + dmc / 22638.0;
    159.79 * x / (1.0 + 100.0 * x)
}

/// A square channel at volume 15.
const BEEP: f64 = 95.88 * 15.0 / (8128.0 + 100.0 * 15.0);

/// The height of the switched noise over DAC level `dmc`.
fn noise_height(volume: f64, dmc: f64) -> f64 {
    mixer(volume, dmc) - mixer(0.0, dmc)
}

/// What was measured, and what is wrong with it.
#[derive(Default)]
struct Report {
    text: Vec<String>,
    faults: Vec<(u8, String)>,
}

// Codes of `Status::Fail`.
const TONE: u8 = 1;
const SEQUENCE: u8 = 2;
const FADE: u8 = 3;
const KIND: u8 = 4;

impl Report {
    fn note(&mut self, text: String) {
        self.text.push(text);
    }

    fn check(&mut self, good: bool, code: u8, reason: impl FnOnce() -> String) {
        if !good {
            self.faults.push((code, reason()));
        }
    }

    fn status(&self) -> Status {
        self.faults.first().map_or(Status::Pass, |f| Status::Fail(f.0))
    }
}

pub fn run(path: &Path, frames: u32) -> TestResult {
    let mut res = TestResult::new(path, "audio-noise");
    let open = || {
        let nes = testrom::open(path, false)?;
        // Input identity only, as for the DMC tests.
        let crc = nes.rom_crc32();
        if crc != 0x6fbc_bbdc || nes.region != Region::Ntsc {
            return Err(format!("not apu_mixer/noise.nes on NTSC; input CRC {crc:08X}"));
        }
        Ok(nes)
    };
    match open().and_then(|first| Ok((first, open()?))) {
        Ok((first, second)) => grade(first, second, frames, &mut res),
        Err(e) => res.status = Status::Error(e),
    }
    res
}

/// Play the program twice: once at 48 kHz for what the player hears, and once
/// with a sample per CPU cycle for the noise bits and the switching.
fn grade(mut heard: Nes, mut traced: Nes, frames: u32, res: &mut TestResult) {
    const RATE: u32 = 48_000;
    heard.enable_audio(RATE);
    let mut pcm = Vec::new();
    while res.frames < frames && !finished(&heard) && !heard.jammed {
        heard.run_frame();
        heard.take_audio(&mut pcm);
        res.frames += 1;
    }
    if heard.jammed {
        res.status = Status::Jammed;
        return;
    }
    if !finished(&heard) {
        res.status = Status::Timeout;
        res.text = format!("the program did not finish in {frames} frames");
        return;
    }
    let mut report = Report::default();
    report.check(heard.peek(0x6000) == 0, SEQUENCE, || "the program reports an error".into());
    if let Some((from, to)) = listen(&pcm, f64::from(RATE), &mut report) {
        let frame = |ms: f64| (ms / 1000.0 * Region::Ntsc.frame_rate()).round() as u32;
        let mut trace = Trace::new();
        for n in 0..frame(to - PAUSE_MS / 3.0) {
            if n == frame(from + PAUSE_MS / 3.0) {
                traced.enable_audio(TRACE_RATE);
            }
            traced.run_frame();
            pcm.clear();
            traced.take_audio(&mut pcm);
            pcm.iter().for_each(|&s| trace.push(s.into()));
        }
        // The last sweep step and volume 15 differ in nothing but the order of
        // the two halves, so they count as one, and share one burst of noise.
        let mut steps = vec![SWEEP_PERIODS; SWEEP - 1];
        steps.push(SWEEP_PERIODS + VOLUME_PERIODS - 1);
        steps.extend([VOLUME_PERIODS; 14]);
        trace.check(&steps, &mut report);
    }
    res.status = report.status();
    let faults = report.faults.into_iter().map(|(_, reason)| format!("WRONG: {reason}"));
    res.text = faults.chain(report.text).collect::<Vec<_>>().join("; ");
}

/// blargg's protocol: a signature at $6001 and the result, below $80, at $6000.
fn finished(nes: &Nes) -> bool {
    [0x6001, 0x6002, 0x6003].map(|a| nes.peek(a)) == [0xDE, 0xB0, 0x61] && nes.peek(0x6000) < 0x80
}

// ------------------------------------------------------------ what is heard

/// Odd harmonics of the switching below the 14 kHz output filter: 1, 3, ... 13.
const HARMONICS: usize = 7;
type Bands = [f64; HARMONICS];

fn harmonic(band: usize) -> f64 {
    (2 * band + 1) as f64
}

/// Squared amplitude of the component at `hz`, and that of white noise with a
/// density of 1 per Hz (Hann window).
fn component(pcm: &[f32], rate: f64, hz: f64) -> (f64, f64) {
    let (mut re, mut im, mut sum, mut squares) = (0.0, 0.0, 0.0, 0.0);
    for (i, &x) in pcm.iter().enumerate() {
        let window = 0.5 - 0.5 * (TAU * i as f64 / pcm.len() as f64).cos();
        let (s, c) = (TAU * hz / rate * i as f64).sin_cos();
        re += f64::from(x) * window * c;
        im += f64::from(x) * window * s;
        sum += window;
        squares += window * window;
    }
    (4.0 * (re * re + im * im) / (sum * sum), 2.0 * rate * squares / (sum * sum))
}

/// Radix-2 transform in place, length a power of two.
fn fft(re: &mut [f64], im: &mut [f64]) {
    let n = re.len();
    for i in 1..n {
        let j = i.reverse_bits() >> (usize::BITS - n.trailing_zeros());
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut size = 2;
    while size <= n {
        for k in 0..size / 2 {
            let (s, c) = (-TAU * k as f64 / size as f64).sin_cos();
            for a in (k..n).step_by(size) {
                let b = a + size / 2;
                let (x, y) = (re[b] * c - im[b] * s, re[b] * s + im[b] * c);
                (re[b], im[b]) = (re[a] - x, im[a] - y);
                (re[a], im[a]) = (re[a] + x, im[a] + y);
            }
        }
        size *= 2;
    }
}

/// Power per Hz around each harmonic, without the tone itself and without
/// anything below 200 Hz.
fn density(pcm: &[f32], rate: f64) -> Bands {
    const N: usize = 4096;
    let mut power = vec![0.0; N / 2];
    let mut blocks = 0.0;
    let window: Vec<f64> = (0..N).map(|i| 0.5 - 0.5 * (TAU * i as f64 / N as f64).cos()).collect();
    for start in (0..(pcm.len() + 1).saturating_sub(N)).step_by(N / 2) {
        let mut re: Vec<f64> = window.iter().zip(&pcm[start..]).map(|(w, &x)| w * f64::from(x)).collect();
        let mut im = vec![0.0; N];
        fft(&mut re, &mut im);
        for (p, (re, im)) in power.iter_mut().zip(re.iter().zip(&im)) {
            *p += re * re + im * im;
        }
        blocks += 1.0;
    }
    let scale = 2.0 / (rate * window.iter().map(|w| w * w).sum::<f64>() * f64::max(blocks, 1.0));
    std::array::from_fn(|band| {
        let (mut sum, mut count) = (0.0, 0.0);
        for (i, p) in power.iter().enumerate() {
            let hz = i as f64 * rate / N as f64;
            let order = hz * PERIOD / CPU_HZ;
            let from_tone = (order - order.round()).abs() * CPU_HZ / PERIOD;
            if hz > 200.0 && from_tone > 60.0 && (order - harmonic(band)).abs() < 1.0 {
                sum += p * scale;
                count += 1.0;
            }
        }
        sum / count
    })
}

/// The recording with the beep as its ruler. The beep has the frequency of the
/// tone to be found, so gain and filters of the output cancel out.
struct Ruler<'a> {
    pcm: &'a [f32],
    rate: f64,
    beep: Bands,
}

impl Ruler<'_> {
    /// Leave 15 ms to the neighbours on both sides.
    fn cut(&self, from_ms: f64, to_ms: f64) -> &[f32] {
        let at = |ms: f64| ((ms / 1000.0 * self.rate) as usize).min(self.pcm.len());
        &self.pcm[at(from_ms + 15.0)..at(to_ms - 15.0)]
    }

    /// Height of the square wave with the same strength as what sounds at the
    /// switching frequency and its odd harmonics. `noise` is the density there,
    /// which contributes to each reading by chance.
    fn tone(&self, pcm: &[f32], noise: &Bands) -> f64 {
        let power: f64 = (0..HARMONICS)
            .map(|band| {
                let (power, chance) = component(pcm, self.rate, harmonic(band) * CPU_HZ / PERIOD);
                power - chance * noise[band]
            })
            .sum();
        BEEP * (power.max(0.0) / self.beep.iter().sum::<f64>()).sqrt()
    }

    /// Squared height of the switched noise, from the density in each band.
    /// Two equally likely levels a height H apart, drawn every 4 cycles and heard
    /// half of the time, have a density of H^2 / CPU_HZ per Hz, and a square wave
    /// of height B has harmonics 2B / (pi * k).
    fn noise(&self, density: &Bands) -> Bands {
        std::array::from_fn(|band| {
            let known = (2.0 * BEEP / (PI * harmonic(band))).powi(2);
            density[band] / self.beep[band] * known * CPU_HZ
        })
    }
}

/// A stretch of the test sound with the same volume, and what the formula says.
struct Window {
    name: String,
    from: f64,
    to: f64,
    /// Height of a step of the DAC.
    step: f64,
    /// Mean squared height of the noise.
    noise: f64,
}

/// The sweep in five parts, then each volume. The sound starts at `start` ms.
const PARTS: usize = 5;

fn windows(start: f64) -> Vec<Window> {
    const STEPS: usize = SWEEP / PARTS;
    let after = |periods: usize| start + periods as f64 * PERIOD_MS;
    let sweep = (0..PARTS).map(|part| {
        let levels = || (0..STEPS).map(|i| (SWEEP - 1 - part * STEPS - i) as f64);
        Window {
            name: format!("sweep part {}", part + 1),
            from: after(part * STEPS * SWEEP_PERIODS),
            to: after((part + 1) * STEPS * SWEEP_PERIODS),
            step: mean(levels().map(|d| (mixer(0.0, d + 13.0) - mixer(0.0, d)) / 13.0)),
            noise: mean(levels().map(|d| noise_height(15.0, d).powi(2))),
        }
    });
    let volumes = FILL.iter().enumerate().map(|(i, fill)| {
        let fill = f64::from((*fill).max(1));
        Window {
            name: format!("volume {}", 15 - i),
            from: after(SWEEP * SWEEP_PERIODS + i * VOLUME_PERIODS),
            to: after(SWEEP * SWEEP_PERIODS + (i + 1) * VOLUME_PERIODS),
            step: mixer(0.0, fill) / fill,
            noise: noise_height((15 - i) as f64, 0.0).powi(2),
        }
    });
    sweep.chain(volumes).collect()
}

fn mean(values: impl Iterator<Item = f64>) -> f64 {
    let (sum, count) = values.fold((0.0, 0.0), |(sum, count), v| (sum + v, count + 1.0));
    sum / count
}

fn db(power: f64) -> f64 {
    10.0 * power.max(1e-30).log10()
}

fn list(values: &[f64], digits: usize) -> String {
    values.iter().map(|v| format!("{v:.digits$}")).collect::<Vec<_>>().join(" ")
}

/// Judge the 48 kHz recording. Returns where the first beep ends and the second
/// one starts, in ms, or nothing without two beeps.
fn listen(pcm: &[f32], rate: f64, report: &mut Report) -> Option<(f64, f64)> {
    if pcm.iter().any(|s| !s.is_finite()) {
        report.check(false, SEQUENCE, || "the sound is not finite".into());
        return None;
    }
    // Beeps: runs of milliseconds near the loudest 1 kHz component of all that
    // lasts, unlike the click at the start. Two periods at a time, which is
    // blind to a constant level.
    const CLICK: usize = 20;
    let ms = (rate / 1000.0) as usize;
    let around = |x: &[f32]| component(x, rate, CPU_HZ / PERIOD).0.sqrt();
    let level: Vec<f64> = pcm.windows(2 * ms).skip(ms / 2).step_by(ms).map(around).collect();
    let lasting = level.windows(CLICK).map(|w| w.iter().fold(f64::MAX, |a, &b| a.min(b)));
    let loud = lasting.fold(1e-4, f64::max) * 0.75;
    let mut beeps: Vec<(usize, usize)> = Vec::new();
    for (i, _) in level.iter().enumerate().filter(|(_, &l)| l > loud) {
        match beeps.last_mut() {
            Some((_, end)) if i <= *end + 2 => *end = i + 1,
            _ => beeps.push((i, i + 1)),
        }
    }
    beeps.retain(|(start, end)| end - start >= CLICK);
    let [first, second] = beeps[..] else {
        report.check(false, SEQUENCE, || format!("{} beeps instead of 2", beeps.len()));
        return None;
    };
    let sound = (SWEEP * SWEEP_PERIODS + FILL.len() * VOLUME_PERIODS) as f64 * PERIOD_MS;
    let (from, to) = (first.1 as f64 + 1.0, second.0 as f64 + 1.0);
    let lengths = [first.1 - first.0, second.1 - second.0];
    report.note(format!("beeps of {} and {} ms, {} ms apart", lengths[0], lengths[1], to - from));
    let expected = sound + 2.0 * PAUSE_MS;
    let timely = (to - from - expected).abs() <= TIME_LIMIT;
    report.check(timely && lengths.iter().all(|&l| (l as f64 - PAUSE_MS).abs() <= TIME_LIMIT), SEQUENCE, || {
        format!("expected beeps of 300 ms, {expected:.0} ms apart (limit {TIME_LIMIT} ms)")
    });
    if !report.faults.is_empty() {
        return None; // nothing is where it should be
    }

    let mut ruler = Ruler { pcm, rate, beep: [0.0; HARMONICS] };
    let whole = [first, second].map(|(a, b)| ruler.cut(a as f64, b as f64));
    ruler.beep = std::array::from_fn(|band| {
        mean(whole.iter().map(|x| component(x, rate, harmonic(band) * CPU_HZ / PERIOD).0))
    });

    let start = from + PAUSE_MS;
    let windows = windows(start);
    let mut tones = Vec::new();
    let mut noises = Vec::new();
    for window in &windows {
        let cut = ruler.cut(window.from, window.to);
        let density = density(cut, rate);
        tones.push(ruler.tone(cut, &density) / window.step);
        noises.push(ruler.noise(&density));
    }
    let worst = (0..tones.len()).fold(0, |w, i| if tones[i] > tones[w] { i } else { w });
    report.note(format!("tone at most {:.2} DAC steps, in {} (limit {TONE_LIMIT})", tones[worst], windows[worst].name));
    report.check(tones[worst] <= TONE_LIMIT, TONE, || format!("tone in {}", windows[worst].name));

    let heights: Vec<f64> = noises.iter().map(|bands| mean(bands.iter().copied())).collect();
    // All of volume 15 sets the level that the rest is compared with.
    let gain = heights[..=PARTS].iter().sum::<f64>() / windows[..=PARTS].iter().map(|w| w.noise).sum::<f64>();
    report.note(format!("noise {:+.2} dB against the mixer formula (limit {LEVEL_LIMIT})", db(gain)));
    report.check(db(gain).abs() <= LEVEL_LIMIT, KIND, || "level of the noise".into());
    if gain < 0.01 {
        return Some((from, to));
    }

    let sweep: Vec<f64> = (0..PARTS).map(|i| db(heights[i] / gain / windows[i].noise)).collect();
    report.note(format!("sweep off by {} dB (limit {SWEEP_LIMIT})", list(&sweep, 2)));
    report.check(sweep.iter().all(|e| e.abs() <= SWEEP_LIMIT), FADE, || "fading in with the DAC level".into());

    // Turn the mixer formula round to read a volume from a height.
    let volume = |power: f64| {
        let height = (power / gain).sqrt();
        12241.0 * height / (159.79 - 100.0 * height)
    };
    let volumes: Vec<f64> = heights[PARTS..].iter().map(|&h| volume(h)).collect();
    report.note(format!("volumes heard as {} (limit {VOLUME_LIMIT})", list(&volumes, 2)));
    let good = |(i, v): (usize, &f64)| (v - (15 - i) as f64).abs() < VOLUME_LIMIT;
    report.check(volumes.iter().enumerate().all(good), FADE, || "fading out with the volume".into());

    let pauses = [(from + 35.0, start), (to - PAUSE_MS, to)].map(|(from, to)| {
        volume(mean(ruler.noise(&density(ruler.cut(from, to), rate)).into_iter()))
    });
    report.check(pauses.iter().all(|&v| v < VOLUME_LIMIT), SEQUENCE, || {
        format!("pauses are not silent, volume {}", list(&pauses, 2))
    });

    let bands: Bands = std::array::from_fn(|band| {
        db(noises.iter().map(|n| n[band]).sum::<f64>() / heights.iter().sum::<f64>())
    });
    report.note(format!("bands around 1 to 13 kHz {} dB (limit {LEVEL_LIMIT})", list(&bands, 2)));
    report.check(bands.iter().all(|b| b.abs() <= LEVEL_LIMIT), KIND, || "the noise is not white".into());
    Some((from, to))
}

// ------------------------------------------------------------ cycle by cycle

const TRACE_RATE: u32 = 1_789_773; // a sample per CPU cycle, very nearly
/// The noise timer at its shortest period, in cycles.
const BIT: usize = 4;

/// The long noise sequence, from the rule on <https://www.nesdev.org/wiki/APU_Noise>:
/// a bit is the exclusive or of the bits 15 and 14 places before it.
struct Sequence {
    bits: Vec<bool>,
    /// Where each group of 15 bits starts (first bit lowest).
    place: Vec<usize>,
}

impl Sequence {
    fn new() -> Self {
        const LENGTH: usize = 0x7fff;
        let mut bits: Vec<bool> = (0..15).map(|i| i == 0).collect();
        while bits.len() < LENGTH {
            bits.push(bits[bits.len() - 15] ^ bits[bits.len() - 14]);
        }
        let mut place = vec![0; LENGTH + 1];
        for start in 0..LENGTH {
            let group = (0..15).fold(0, |g, i| g | usize::from(bits[(start + i) % LENGTH]) << i);
            place[group] = start;
        }
        Self { bits, place }
    }
}

/// Follows the DAC levels behind the PCM. Assumes the output filters of
/// nes-apu/src/resampler.rs, like the DMC tests.
struct Trace {
    sequence: Sequence,
    // Feedback of the low-pass and high-pass filters, gain of the latter.
    poles: [f64; 2],
    gain: f64,
    now: usize,
    last_pcm: f64,
    last_high_pass: f64,
    level: f64,
    // Samples without a change, and the levels since the last long flat stretch.
    flat: usize,
    burst: Vec<f64>,
    // Of the last burst: its end, height, and place in the sequence at a time.
    last_end: usize,
    height: f64,
    place: Option<(usize, usize)>,
    /// Bursts in a row with the same height.
    steps: Vec<usize>,
    bits: usize,
    wrong: usize,
    jumps: usize,
    irregular: usize,
}

impl Trace {
    fn new() -> Self {
        let warped = [14_000.0, 37.0].map(|hz| (PI * hz / f64::from(TRACE_RATE)).tan());
        Self {
            sequence: Sequence::new(),
            poles: warped.map(|k| (1.0 - k) / (1.0 + k)),
            gain: 1.0 / (1.0 + warped[1]),
            now: 0,
            last_pcm: 0.0,
            last_high_pass: 0.0,
            level: 0.0,
            flat: 0,
            burst: Vec::new(),
            last_end: 0,
            height: 0.0,
            place: None,
            steps: Vec::new(),
            bits: 0,
            wrong: 0,
            jumps: 0,
            irregular: 0,
        }
    }

    fn push(&mut self, pcm: f64) {
        // Undo the two bilinear one-pole filters. The low-pass leaves the mean
        // of two neighbours, the high-pass an unknown constant.
        let high_pass = (pcm - self.poles[0] * self.last_pcm) / (1.0 - self.poles[0]);
        let change = (high_pass - self.poles[1] * self.last_high_pass) / self.gain;
        self.level += change;
        self.last_pcm = pcm;
        self.last_high_pass = high_pass;

        // The gaps between the bursts are flat. The noise never is for more
        // than 15 bits.
        const GAP: usize = 200;
        self.now += 1;
        if change.abs() > 0.0005 {
            if self.flat >= GAP {
                self.burst.clear();
            }
            self.flat = 0;
        } else {
            self.flat += 1;
            if self.flat == GAP {
                self.end_burst(self.now - GAP);
            }
        }
        if self.flat < GAP && self.burst.len() < 4 * HALF {
            self.burst.push(self.level);
        }
    }

    /// The DAC filled the gap at `end`, which starts the other half of the period.
    fn end_burst(&mut self, end: usize) {
        let length = self.burst.len().saturating_sub(200);
        if length < HALF / 2 {
            return; // the start of the program
        }
        // The volume goes to 0 four cycles before the DAC level goes up.
        let from = length.saturating_sub(HALF - 8);
        let levels = self.burst[from..length - 8].to_vec();
        let (low, high) = levels.iter().fold((f64::MAX, f64::MIN), |(l, h), &x| (l.min(x), h.max(x)));
        let height = high - low;
        if self.steps.is_empty() || (height / self.height - 1.0).abs() > 0.002 {
            self.steps.push(0);
        } else if (end - self.last_end).abs_diff(PERIOD as usize) > 2 {
            self.irregular += 1;
        }
        *self.steps.last_mut().unwrap() += 1;
        self.height = height;
        self.last_end = end;

        // The output is high while the bit is 0. Read whole runs of equal bits.
        let is_low: Vec<bool> = levels.iter().map(|&x| x < (low + high) / 2.0).collect();
        let turns: Vec<usize> = (1..is_low.len()).filter(|&i| is_low[i] != is_low[i - 1]).collect();
        let mut bits = Vec::new();
        for run in turns.windows(2) {
            let count = (run[1] - run[0] + BIT / 2) / BIT;
            if (run[1] - run[0]).abs_diff(count * BIT) > 1 {
                self.wrong += 1;
            }
            bits.extend(std::iter::repeat_n(is_low[run[0]], count));
        }
        self.bits += bits.len();
        if bits.len() < 15 {
            self.wrong += 15;
            return;
        }
        let group = (0..15).fold(0, |g, i| g | usize::from(bits[i]) << i);
        let place = self.sequence.place[group];
        let length = self.sequence.bits.len();
        self.wrong += (15..bits.len()).filter(|i| bits[*i] != self.sequence.bits[(place + i) % length]).count();
        // The shift register keeps running while the volume is 0.
        let time = end - levels.len() + turns[0];
        if let Some((then, before)) = self.place {
            let passed = (time - then + BIT / 2) / BIT;
            self.jumps += usize::from((before + passed) % length != place);
        }
        self.place = Some((time, place));
    }

    fn check(&self, steps: &[usize], report: &mut Report) {
        let bursts: usize = self.steps.iter().sum();
        report.note(format!("{bursts} bursts in {} steps, {} noise bits", self.steps.len(), self.bits));
        // One interval is longer: the last burst of the sweep runs into the first
        // one of volume 15.
        report.check(self.steps == steps && self.irregular == 1, SEQUENCE, || {
            let odd = self.steps.iter().zip(steps).position(|(a, b)| a != b);
            let odd = odd.unwrap_or(self.steps.len().min(steps.len()));
            format!(
                "expected {} bursts in {} steps; first different step {}, {} odd intervals instead of 1",
                steps.iter().sum::<usize>(),
                steps.len(),
                odd + 1,
                self.irregular
            )
        });
        report.check(self.bits >= 150 * bursts.max(1) && self.wrong + self.jumps == 0, KIND, || {
            format!("{} bits and {} bursts are not from the long sequence at 4 cycles a bit", self.wrong, self.jumps)
        });
    }
}

#[cfg(test)]
mod tests;
