use super::*;

/// The program and the console written down a second time, without the emulator:
/// levels from formulas, a shift register, box averages and RC filters.
#[derive(Clone)]
struct Console {
    mixer: fn(f64, f64) -> f64,
    beep: f64,
    /// Noise volumes in order, and the DAC level that fills the gaps of each.
    volumes: Vec<(f64, f64)>,
    /// How far above the noise the DAC goes during the sweep, which has so many
    /// steps of so many periods and ends at DAC level 0.
    sweep_fill: f64,
    sweep: (usize, usize),
    volume_periods: usize,
    volume_15: f64,
    /// Feedback from the bit this many places up, and cycles per bit.
    tap: u32,
    bit: usize,
    /// The shift register waits while the volume is 0.
    waits: bool,
    /// Cycles left out of one gap.
    slip: usize,
}

impl Default for Console {
    fn default() -> Self {
        Self {
            mixer,
            beep: BEEP,
            volumes: FILL.iter().enumerate().map(|(i, &fill)| (15.0 - i as f64, fill.into())).collect(),
            sweep_fill: 13.0,
            sweep: (SWEEP, SWEEP_PERIODS),
            volume_periods: VOLUME_PERIODS,
            volume_15: 15.0,
            tap: 1,
            bit: 4,
            waits: false,
            slip: 0,
        }
    }
}

struct Tape {
    rate: f64,
    pcm: Vec<f32>,
    filled: f64,
    sum: f64,
    smooth: Option<f64>,
    middle: f64,
    register: u32,
    bit_age: usize,
}

impl Tape {
    fn new(rate: f64) -> Self {
        Self { rate, pcm: Vec::new(), filled: 0.0, sum: 0.0, smooth: None, middle: 0.0, register: 1, bit_age: 0 }
    }

    fn hold(&mut self, level: f64, cycles: f64) {
        let sample = CPU_HZ / self.rate;
        let mut left = cycles;
        while left > 0.0 {
            let part = left.min(sample - self.filled);
            self.sum += part * level;
            self.filled += part;
            left -= part;
            if self.filled > sample - 1e-9 {
                let mean = self.sum / sample;
                let share = |hz: f64| 1.0 - (-TAU * hz / self.rate).exp();
                let smooth = self.smooth.get_or_insert(mean);
                if self.pcm.is_empty() {
                    self.middle = mean;
                }
                *smooth += share(14_000.0) * (mean - *smooth);
                self.middle += share(37.0) * (*smooth - self.middle);
                self.pcm.push((*smooth - self.middle) as f32);
                (self.filled, self.sum) = (0.0, 0.0);
            }
        }
    }

    fn noise(&mut self, console: &Console, volume: f64, dac: f64, cycles: usize) {
        let mut left = cycles;
        let quiet = (console.mixer)(0.0, dac);
        let loud = (console.mixer)(volume, dac);
        while left > 0 {
            let part = left.min(console.bit - self.bit_age);
            self.hold(if self.register & 1 == 0 { loud } else { quiet }, part as f64);
            left -= part;
            if console.waits && volume == 0.0 {
                continue;
            }
            self.bit_age += part;
            if self.bit_age == console.bit {
                self.bit_age = 0;
                let feedback = (self.register ^ (self.register >> console.tap)) & 1;
                self.register = self.register >> 1 | feedback << 14;
            }
        }
    }

    fn beep(&mut self, height: f64, level: f64) {
        let pause = PAUSE_MS / 1000.0 * CPU_HZ;
        self.hold(level, pause);
        let mut left = pause;
        while left > 0.0 {
            self.hold(level + height, left.min(HALF as f64));
            self.hold(level, (left - HALF as f64).clamp(0.0, HALF as f64));
            left -= PERIOD;
        }
        self.hold(level, pause);
    }
}

impl Console {
    /// The switched noise. In each half the DAC follows the volume by 4 cycles.
    fn sound(&self, tape: &mut Tape) {
        let mut before = 127.0;
        for low in (0..self.sweep.0).rev() {
            let low = low as f64;
            let high = low + self.sweep_fill;
            for _ in 0..self.sweep.1 {
                tape.noise(self, 0.0, before, 4);
                tape.noise(self, 0.0, high, HALF - 4);
                tape.noise(self, self.volume_15, high, 4);
                tape.noise(self, self.volume_15, low, HALF - 4);
                before = low;
            }
        }
        let mut slip = self.slip;
        for &(volume, fill) in &self.volumes {
            for _ in 0..self.volume_periods {
                tape.noise(self, volume, before, 4);
                tape.noise(self, volume, 0.0, HALF - 4);
                tape.noise(self, 0.0, 0.0, 4);
                tape.noise(self, 0.0, fill, HALF - 4 - slip);
                before = fill;
                slip = 0;
            }
        }
    }

    fn recording(&self) -> Vec<f32> {
        let mut tape = Tape::new(48_000.0);
        tape.beep(self.beep, (self.mixer)(0.0, 127.0));
        self.sound(&mut tape);
        tape.beep(self.beep, 0.0);
        tape.pcm
    }
}

fn hear(pcm: &[f32]) -> Report {
    let mut report = Report::default();
    listen(pcm, 48_000.0, &mut report);
    report
}

/// The reasons for a failure, all of which must be among `allowed`.
fn faults(report: &Report, allowed: &[&str]) -> usize {
    for (_, reason) in &report.faults {
        assert!(allowed.iter().any(|a| reason.contains(a)), "{:?}\n{:?}", report.faults, report.text);
    }
    report.faults.len()
}

fn blames(report: &Report, reason: &str) {
    assert!(report.faults.iter().any(|f| f.1.contains(reason)), "{reason}: {:?}", report.faults);
}

#[test]
fn accepts_the_program_on_the_published_mixer_at_any_volume_control_setting() {
    let pcm = Console::default().recording();
    let report = hear(&pcm);
    assert_eq!(faults(&report, &[]), 0);
    for gain in [0.5, 2.0] {
        let other: Vec<f32> = pcm.iter().map(|s| s * gain).collect();
        assert_eq!(hear(&other).text, report.text);
        assert_eq!(faults(&hear(&other), &[]), 0);
    }
}

#[test]
fn silence_and_beeps_alone_are_not_enough() {
    assert_eq!(faults(&hear(&[]), &["0 beeps"]), 1);
    assert_eq!(faults(&hear(&vec![0.0; 900_000]), &["0 beeps"]), 1);
    let nothing = Console { sweep_fill: 0.0, volume_15: 0.0, volumes: vec![(0.0, 0.0); 16], ..Console::default() };
    let mut pcm = nothing.recording();
    assert_eq!(faults(&hear(&pcm), &["level of the noise"]), 1);
    pcm[500_000] = f32::NAN;
    assert_eq!(faults(&hear(&pcm), &["not finite"]), 1);
}

#[test]
fn missing_or_misplaced_dac_levels_leave_a_tone() {
    for share in [0.0, 0.75, 1.25] {
        let mut console = Console { sweep_fill: 13.0 * share, ..Console::default() };
        console.volumes.iter_mut().for_each(|v| v.1 *= share);
        assert_eq!(faults(&hear(&console.recording()), &["tone in"]), 1, "{share}");
    }
}

#[test]
fn missing_noise_leaves_a_tone_too() {
    let mut console = Console { volume_15: 0.0, ..Console::default() };
    console.volumes.iter_mut().for_each(|v| v.0 = 0.0);
    assert_eq!(faults(&hear(&console.recording()), &["tone in", "level of the noise"]), 2);
}

#[test]
fn noise_must_fade_as_the_mixer_formula_says() {
    // The linear approximation of the same page: no fading in at all.
    let linear = Console {
        mixer: |noise, dmc| 0.00494 * noise + 0.00335 * dmc,
        beep: 0.00752 * 15.0,
        ..Console::default()
    };
    let report = hear(&linear.recording());
    faults(&report, &["tone in", "level of the noise", "fading"]);
    blames(&report, "fading in");

    // Volumes on a square law, with DAC levels to match so that no tone is left.
    let mut curve = Console::default();
    for (volume, fill) in &mut curve.volumes {
        *volume *= *volume / 15.0;
        *fill = 0.865 * *volume;
    }
    assert_eq!(faults(&hear(&curve.recording()), &["fading out"]), 1);

    // Two volumes in the wrong order, each with its own DAC level.
    let mut swapped = Console::default();
    swapped.volumes.swap(5, 6);
    assert_eq!(faults(&hear(&swapped.recording()), &["fading out"]), 1);
}

#[test]
fn noise_must_be_white_and_of_the_shortest_period() {
    let short = Console { tap: 6, ..Console::default() };
    blames(&hear(&short.recording()), "not white");
    let slow = Console { bit: 8, ..Console::default() };
    assert_eq!(faults(&hear(&slow.recording()), &["level of the noise"]), 1);
}

#[test]
fn the_sound_must_be_complete_and_the_pauses_silent() {
    let mut early = Console::default();
    early.volumes.truncate(10);
    assert_eq!(faults(&hear(&early.recording()), &["expected beeps"]), 1);
    let mut cut = Console::default();
    cut.volumes[10..].fill((0.0, 0.0));
    assert_eq!(faults(&hear(&cut.recording()), &["fading out"]), 1);

    let mut pcm = Console::default().recording();
    for (i, s) in pcm.iter_mut().enumerate() {
        *s += 0.002 * (i as f32 * 0.9).sin(); // a whine at 6.9 kHz
    }
    blames(&hear(&pcm), "pauses");
}

/// A short program, cycle by cycle: 3 steps of the sweep and 3 volumes.
fn follow(change: impl Fn(&mut Console)) -> Report {
    let mut console = Console { sweep: (3, 4), volume_periods: 6, ..Console::default() };
    console.volumes.truncate(3);
    change(&mut console);
    let mut tape = Tape::new(TRACE_RATE.into());
    tape.hold(mixer(0.0, 127.0), 5000.0);
    console.sound(&mut tape);
    tape.hold(mixer(0.0, 0.0), 5000.0);
    let mut trace = Trace::new();
    tape.pcm.iter().for_each(|&s| trace.push(s.into()));
    let mut report = Report::default();
    trace.check(&[4, 4, 4 + 6 - 1, 6, 6], &mut report);
    report
}

#[test]
fn every_burst_and_every_noise_bit_counts() {
    assert_eq!(faults(&follow(|_| ()), &[]), 0);
    let sequence = &["long sequence"];
    assert_eq!(faults(&follow(|c| c.tap = 6), sequence), 1);
    assert_eq!(faults(&follow(|c| c.bit = 8), sequence), 1);
    assert_eq!(faults(&follow(|c| c.waits = true), sequence), 1);
    assert!(faults(&follow(|c| c.volume_periods = 5), &["expected"]) == 1);
    assert!(faults(&follow(|c| c.sweep = (3, 5)), &["expected"]) == 1);
    assert!(faults(&follow(|c| c.volumes.truncate(2)), &["expected"]) == 1);
    assert!(faults(&follow(|c| c.slip = 8), &["expected"]) == 1);
    let none = follow(|c| {
        c.volume_15 = 0.0;
        c.volumes.fill((0.0, 0.0));
    });
    blames(&none, "long sequence");
    blames(&follow(|c| c.bit = 2), "long sequence");
}

#[test]
fn the_trace_survives_anything() {
    let mut random = 1u32;
    for scale in [0.0, 1e-3, 1.0, f64::MAX] {
        let mut trace = Trace::new();
        for _ in 0..200_000 {
            random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            trace.push((f64::from(random >> 16) / 65536.0 - 0.5) * scale);
        }
        let mut report = Report::default();
        trace.check(&[1], &mut report);
        assert!(!report.faults.is_empty());
    }
}

// ---------------------------------------------------------- with the cartridge

fn rom() -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test-roms/ntr/apu_mixer/noise.nes");
    std::fs::read(path).unwrap()
}

/// Bytes of the program, and what to put in their place.
type Change<'a> = (&'a [u8], &'a [u8]);

fn play(changes: &[Change]) -> TestResult {
    let mut rom = rom();
    for (old, new) in changes {
        assert_eq!(old.len(), new.len());
        let places: Vec<usize> = (0..rom.len() - old.len()).filter(|&i| rom[i..].starts_with(old)).collect();
        assert!(!places.is_empty(), "{old:02x?}");
        for i in places {
            rom[i..i + new.len()].copy_from_slice(new);
        }
    }
    let open = || Nes::from_rom(&rom).unwrap();
    let mut res = TestResult::new(Path::new("noise.nes"), "audio-noise");
    grade(open(), open(), 1300, &mut res);
    println!("{changes:02x?}\n  {} {}", res.status_str(), res.text);
    res
}

#[test]
#[ignore = "requires apu_mixer/noise.nes"]
fn noise_rom_passes() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test-roms/ntr/apu_mixer/noise.nes");
    let res = run(&path, 1300);
    assert!(res.passed(), "{} {}", res.status_str(), res.text);
    assert_eq!(run(&path, 1000).status, Status::Timeout);
    let other = run(&path.with_file_name("square.nes"), 1300);
    assert!(matches!(other.status, Status::Error(_)));
}

#[test]
#[ignore = "requires apu_mixer/noise.nes"]
fn a_changed_noise_rom_fails() {
    const STA_4011: &[u8] = &[0x8d, 0x11, 0x40, 0x08, 0x48]; // sta $4011, then the delay
    const STX_4011: &[u8] = &[0x8e, 0x11, 0x40, 0x08, 0x48];
    const STY_4011: &[u8] = &[0x8c, 0x11, 0x40, 0x08, 0x48];
    const VOLUMES: &[u8] = &[13, 12, 11, 10, 9, 9, 8, 7, 6, 5, 4, 4, 3, 2, 1, 0];
    let cases: [(&str, &[Change]); 8] = [
        ("tone in", &[(STA_4011, &[0x8d, 0x11, 0x41, 0x08, 0x48]), (STX_4011, &[0x8e, 0x11, 0x41, 0x08, 0x48]), (STY_4011, &[0x8c, 0x11, 0x41, 0x08, 0x48])]),
        ("tone in volume 1", &[(VOLUMES, &[16, 15, 14, 13, 11, 11, 10, 9, 8, 6, 5, 5, 4, 3, 1, 0])]),
        ("tone in volume 1", &[(VOLUMES, &[10, 9, 8, 8, 7, 7, 6, 5, 5, 4, 3, 3, 2, 2, 1, 0])]),
        ("level of the noise", &[(&[0x49, 0x3f, 0xaa], &[0xa9, 0x30, 0xaa]), (&[0xa9, 0x3f, 0x8d, 0x0c, 0x40], &[0xa9, 0x30, 0x8d, 0x0c, 0x40])]),
        ("long sequence", &[(&[0xa9, 0, 0x8d, 0x0e, 0x40], &[0xa9, 0x80, 0x8d, 0x0e, 0x40])]),
        ("level of the noise", &[(&[0xa9, 0, 0x8d, 0x0e, 0x40], &[0xa9, 0x01, 0x8d, 0x0e, 0x40])]),
        // The volumes from 0 up to 15.
        ("fading out", &[(&[0xa9, 0, 0x48, 0x20], &[0xa9, 15, 0x48, 0x20]), (&[0x69, 1, 0xc9, 0x10, 0xd0], &[0x69, 0xff, 0xc9, 0xff, 0xd0])]),
        // 256 periods fewer at each volume.
        ("expected beeps", &[(&[0xa9, 2, 0x85, 0x0b], &[0xa9, 1, 0x85, 0x0b])]),
    ];
    for (reason, changes) in cases {
        let res = play(changes);
        assert!(matches!(res.status, Status::Fail(_)) && res.text.contains(reason), "{reason}: {}", res.text);
    }
}
