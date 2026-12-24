//! Pitch and loudness of the expansion chips against what the NESdev wiki says
//! about each, in units of the 2A03.
use super::*;

/// One 2A03 pulse at volume 15: <https://www.nesdev.org/wiki/APU_Mixer>.
const APU_PULSE: f32 = 95.88 / (8128.0 / 15.0 + 100.0);

type Writes<'a> = &'a [(u16, u8)];

fn playing(mapper: u16, submapper: u8, writes: Writes) -> Box<dyn Mapper> {
    let mut m = board(mapper, submapper, 8, 4);
    for &(addr, value) in writes {
        m.cpu_write(addr, value);
    }
    m
}

fn record(m: &mut dyn Mapper, cycles: usize) -> Vec<f32> {
    let clock = |_| {
        m.cpu_clock();
        m.audio_output()
    };
    (0..cycles).map(clock).collect()
}

fn range(sound: &[f32]) -> (f32, f32) {
    sound.iter().fold((f32::MAX, f32::MIN), |(low, high), &s| (low.min(s), high.max(s)))
}

/// Cycles from one time the output leaves its lowest level to the next.
fn period(sound: &[f32]) -> usize {
    let (low, _) = range(sound);
    let mut starts = (1..sound.len()).filter(|&i| sound[i - 1] == low && sound[i] > low);
    let first = starts.next().expect("a tone");
    starts.next().expect("a second period") - first
}

/// The frequency formulas of "Sunsoft 5B audio", "VRC6 audio", "MMC5 audio" and
/// "Namco 163 audio" (<https://www.nesdev.org/wiki/Sunsoft_5B_audio> ...).
#[test]
fn tones_have_the_periods_of_the_published_formulas() {
    let check = |chip: &str, mapper, submapper, writes: Writes, expected: usize| {
        let mut m = playing(mapper, submapper, writes);
        assert_eq!(period(&record(&mut *m, 3 * expected + 100)), expected, "{chip}: {writes:x?}");
    };
    // 5B: CPU / (32 x period), and period 0 sounds like 1.
    for t in [0u16, 1, 2, 3, 0x123, 0xfff] {
        let [low, high] = t.to_le_bytes();
        for (channel, tone_only) in [(0, 0x3e), (1, 0x3d), (2, 0x3b)] {
            let writes = [
                (0xc000, 7), (0xe000, tone_only), (0xc000, 8 + channel), (0xe000, 15),
                (0xc000, 2 * channel), (0xe000, low), (0xc000, 2 * channel + 1), (0xe000, high),
            ];
            check("5B", 69, 0, &writes, 32 * usize::from(t.max(1)));
        }
    }
    for t in [0u16, 1, 100, 0x7ff, 0xfff] {
        let [low, high] = t.to_le_bytes();
        let clocks = usize::from(t) + 1;
        // VRC6: CPU / (16 x (t + 1)) for the pulses, CPU / (14 x (t + 1)) for the sawtooth.
        for (base, control, steps) in [(0x9000, 0x7f, 16), (0xa000, 0x0f, 16), (0xb000, 42, 14)] {
            let writes = [(base, control), (base + 1, low), (base + 2, 0x80 | high)];
            check("VRC6", 24, 0, &writes, steps * clocks);
        }
        // MMC5: CPU / (16 x (t + 1)), as in the APU but audible below 8, too.
        if t <= 0x7ff {
            for base in [0x5000, 0x5004] {
                let writes = [(0x5015, 3), (base, 0xbf), (base + 2, low), (base + 3, high)];
                check("MMC5", 5, 0, &writes, 16 * clocks);
            }
        }
    }
    // N163: CPU x p / (15 x 65536 x length x channels). Here p is 65536 or half of it,
    // with 4 samples: two at the bottom and two at the top.
    for channels in [1u8, 2, 8] {
        for (frequency, factor) in [((0, 1), 1), ((0x80, 0), 2)] {
            let writes = [
                (0xf800, 0x80), (0x4800, 0x00), (0x4800, 0xff),
                (0xf800, 0xf8), (0x4800, 0), (0x4800, 0), (0x4800, frequency.0), (0x4800, 0),
                (0x4800, 0xfc | frequency.1), (0x4800, 0), (0x4800, 0), (0x4800, (channels - 1) << 4 | 15),
            ];
            check("N163", 19, 4, &writes, 15 * 4 * usize::from(channels) * factor);
        }
    }
}

/// How loud each chip is next to an APU pulse at volume 15, as far as its page
/// gives a number.
#[test]
fn levels_have_the_published_ratios_to_the_2a03() {
    let swing = |mapper, submapper, writes: Writes| {
        let (low, high) = range(&record(&mut *playing(mapper, submapper, writes), 4000));
        (high - low) / APU_PULSE
    };
    let near = |value: f32, expected: f32, what: &str| {
        assert!((value / expected - 1.0).abs() < 0.05, "{what}: {value} instead of {expected}");
    };
    // "VRC6 audio": a full pulse is about one of the 2A03. The pulses' 4 bits and the
    // upper 5 of the sawtooth are added up and go through one linear converter.
    for volume in [1u8, 8, 15] {
        let pulse = swing(24, 0, &[(0x9000, 0x70 | volume), (0x9002, 0x80)]);
        near(pulse, f32::from(volume) / 15.0, "VRC6 pulse");
    }
    near(swing(24, 0, &[(0xb000, 42), (0xb002, 0x80)]), 31.0 / 15.0, "VRC6 sawtooth");
    let all = [(0x9000, 0xff), (0x9002, 0x80), (0xa000, 0xff), (0xa002, 0x80), (0xb000, 42), (0xb002, 0x80)];
    near(range(&record(&mut *playing(24, 0, &all), 4000)).1 / APU_PULSE, 61.0 / 15.0, "VRC6 altogether");

    // "MMC5 audio": pulses and PCM are as loud as the APU's, with the opposite
    // polarity. The PCM's eighth bit makes it up to twice as loud.
    let pulse = [(0x5015, 1), (0x5000, 0xbf), (0x5003, 1)];
    let (low, high) = range(&record(&mut *playing(5, 0, &pulse), 8192));
    assert_eq!(high, 0.0);
    near(-low / APU_PULSE, 1.0, "MMC5 pulse");
    for (value, times) in [(127, 1.0), (254, 2.0)] {
        let dmc = 159.79 / (22638.0 / 127.0 + 100.0); // "APU Mixer"
        near(-playing(5, 0, &[(0x5011, value)]).audio_output() / dmc, times, "MMC5 PCM");
    }

    // "NES 2.0 submappers", 019: with one channel, louder than the APU by so many dB.
    let wave = [
        (0xf800, 0x80), (0x4800, 0x00), (0x4800, 0xff), (0xf800, 0xfc), (0x4800, 0xfd), (0x4800, 0), (0x4800, 0),
        (0x4800, 15),
    ];
    for (submapper, from, to) in [(3, 11.0, 13.0), (4, 16.0, 17.0), (5, 18.0, 19.5)] {
        let db = 20.0 * swing(19, submapper, &wave).log10();
        assert!((from..=to).contains(&db), "N163 submapper {submapper}: {db} dB");
    }
    assert_eq!(swing(19, 2, &wave), 0.0, "submapper 2 has no expansion sound");
}

/// "Sunsoft 5B audio" gives no ratio to the 2A03, only that a volume is two steps of
/// 1.5 dB and that 0 is silent.
#[test]
fn the_5bs_volumes_are_3_db_apart() {
    let level = |volume| {
        let writes = [(0xc000, 7), (0xe000, 0x3f), (0xc000, 8), (0xe000, volume)];
        playing(69, 0, &writes).audio_output()
    };
    assert_eq!(level(0), 0.0);
    for volume in 1..15 {
        let db = 20.0 * (level(volume + 1) / level(volume)).log10();
        assert!((db - 3.0).abs() < 0.01, "volume {volume}: {db} dB to the next");
    }
}
