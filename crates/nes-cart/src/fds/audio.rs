//! Famicom Disk System sound: one 64-step, 6-bit wavetable voice with a
//! volume envelope, frequency modulated by a second unit that steps through
//! a 64-entry table of 3-bit deltas. Registers `$4040-$4092`. See the NESdev
//! wiki, "FDS audio" (the modulation arithmetic is taken from there).

/// Mod table entry → counter change. Entry 4 resets the counter to 0.
const MOD_STEPS: [i8; 8] = [0, 1, 2, 4, 0, -4, -2, -1];
/// `$4089` master volume: 2/2, 2/3, 2/4, 2/5 of full scale (×36 ÷ 1152).
const MASTER_VOLUME: [u32; 4] = [36, 24, 17, 14];
/// Full-scale FDS output is about 2.4 times a full-volume 2A03 pulse
/// (NESdev "FDS audio", mixing); one such pulse is ≈ 0.1494 here.
const FULL_SCALE: f32 = 2.4 * 0.1494;
/// The adapter's output has a first-order low-pass near 2 kHz. This is its
/// coefficient per CPU cycle: 1 - exp(-2π · 2000 / 1 789 773).
const LOW_PASS: f32 = 0.006_997;

#[derive(serde::Serialize, serde::Deserialize, Default, Clone)]
struct Envelope {
    speed: u8,
    gain: u8,
    off: bool,
    increase: bool,
    frequency: u16,
    timer: u32,
}

impl Envelope {
    fn write(&mut self, reg: u16, value: u8, master_speed: u8) {
        match reg & 3 {
            0 => {
                self.speed = value & 0x3f;
                self.increase = value & 0x40 != 0;
                self.off = value & 0x80 != 0;
                self.reset_timer(master_speed);
                if self.off {
                    self.gain = self.speed;
                }
            }
            2 => self.frequency = (self.frequency & 0x0f00) | u16::from(value),
            3 => self.frequency = (self.frequency & 0x00ff) | (u16::from(value & 0x0f) << 8),
            _ => {}
        }
    }

    fn reset_timer(&mut self, master_speed: u8) {
        self.timer = 8 * (u32::from(self.speed) + 1) * u32::from(master_speed);
    }

    /// True when the gain moved.
    fn tick(&mut self, master_speed: u8) -> bool {
        if self.off || master_speed == 0 {
            return false;
        }
        self.timer = self.timer.saturating_sub(1);
        if self.timer > 0 {
            return false;
        }
        self.reset_timer(master_speed);
        if self.increase && self.gain < 32 {
            self.gain += 1;
        } else if !self.increase && self.gain > 0 {
            self.gain -= 1;
        }
        true
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone)]
pub(crate) struct FdsAudio {
    #[serde(with = "crate::byte_array")]
    wave: [u8; 64],
    wave_write: bool,
    halt_wave: bool,
    envelopes_off: bool,
    master_volume: u8,
    master_speed: u8,
    volume: Envelope,
    wave_position: u8,
    wave_accumulator: u16,

    modulator: Envelope,
    #[serde(with = "crate::byte_array")]
    mod_table: [u8; 64],
    mod_position: u8,
    mod_counter: i8,
    mod_halt: bool,
    mod_accumulator: u16,
    mod_output: i32,

    level: u8,
    filtered: f32,
}

impl Default for FdsAudio {
    fn default() -> Self {
        FdsAudio {
            wave: [0; 64],
            wave_write: false,
            halt_wave: false,
            envelopes_off: false,
            master_volume: 0,
            master_speed: 0xe8,
            volume: Envelope::default(),
            wave_position: 0,
            wave_accumulator: 0,
            modulator: Envelope::default(),
            mod_table: [0; 64],
            mod_position: 0,
            mod_counter: 0,
            mod_halt: true,
            mod_accumulator: 0,
            mod_output: 0,
            level: 0,
            filtered: 0.0,
        }
    }
}

impl FdsAudio {
    pub(super) fn validate(&self) -> Result<(), String> {
        if self.wave_position >= 64 || self.mod_position >= 64 || self.master_volume >= 4
            || self.mod_table.iter().any(|&entry| entry >= 8)
            || self.wave.iter().any(|&sample| sample >= 64)
            || !(-64..=63).contains(&self.mod_counter)
            || !(-16384..=16384).contains(&self.mod_output)
            || !(0.0..=63.0).contains(&self.filtered)
            || [&self.volume, &self.modulator].iter().any(|e| {
                e.frequency > 0xfff || e.gain > 63 || e.speed > 63
            })
        {
            return Err("Invalid FDS audio state".into());
        }
        Ok(())
    }

    pub fn read(&self, addr: u16, open_bus: u8) -> u8 {
        match addr {
            0x4040..=0x407f => (open_bus & 0xc0) | self.wave[usize::from(addr & 0x3f)],
            0x4090 => (open_bus & 0xc0) | self.volume.gain,
            0x4092 => (open_bus & 0xc0) | self.modulator.gain,
            _ => open_bus,
        }
    }

    pub fn write(&mut self, addr: u16, value: u8) {
        match addr {
            0x4040..=0x407f => {
                if self.wave_write {
                    self.wave[usize::from(addr & 0x3f)] = value & 0x3f;
                }
            }
            0x4080 | 0x4082 => self.volume.write(addr, value, self.master_speed),
            0x4083 => {
                self.envelopes_off = value & 0x40 != 0;
                self.halt_wave = value & 0x80 != 0;
                if self.halt_wave {
                    self.wave_accumulator = 0;
                }
                if self.envelopes_off {
                    self.volume.reset_timer(self.master_speed);
                    self.modulator.reset_timer(self.master_speed);
                }
                self.volume.write(addr, value, self.master_speed);
            }
            0x4084 | 0x4086 => self.modulator.write(addr, value, self.master_speed),
            0x4085 => {
                self.set_mod_counter(value & 0x7f);
                self.update_mod_output();
            }
            0x4087 => {
                self.modulator.write(addr, value, self.master_speed);
                self.mod_halt = value & 0x80 != 0;
                if self.mod_halt {
                    self.mod_accumulator = 0;
                }
            }
            0x4088 => {
                // Only while the modulator is halted. Each write fills two entries.
                if self.mod_halt {
                    let p = usize::from(self.mod_position);
                    self.mod_table[p & 0x3f] = value & 7;
                    self.mod_table[(p + 1) & 0x3f] = value & 7;
                    self.mod_position = (self.mod_position + 2) & 0x3f;
                }
            }
            0x4089 => {
                self.master_volume = value & 3;
                self.wave_write = value & 0x80 != 0;
            }
            0x408a => self.master_speed = value,
            _ => {}
        }
    }

    /// A 7-bit two's-complement counter.
    fn set_mod_counter(&mut self, value: u8) {
        self.mod_counter = ((value << 1) as i8) >> 1;
    }

    fn mod_enabled(&self) -> bool {
        !self.mod_halt && self.modulator.frequency > 0
    }

    /// NESdev "FDS audio": counter × gain with its odd rounding, wrapped,
    /// then scaled by the pitch.
    fn update_mod_output(&mut self) {
        let mut temp = i32::from(self.mod_counter) * i32::from(self.modulator.gain);
        let remainder = temp & 0x0f;
        temp >>= 4;
        if remainder > 0 && temp & 0x80 == 0 {
            temp += if self.mod_counter < 0 { -1 } else { 2 };
        }
        if temp >= 192 {
            temp -= 256;
        } else if temp < -64 {
            temp += 256;
        }
        temp *= i32::from(self.volume.frequency);
        let remainder = temp & 0x3f;
        temp >>= 6;
        if remainder >= 32 {
            temp += 1;
        }
        self.mod_output = temp;
    }

    /// One CPU cycle.
    pub fn clock(&mut self) {
        if !self.halt_wave && !self.envelopes_off {
            self.volume.tick(self.master_speed);
            if self.modulator.tick(self.master_speed) {
                self.update_mod_output();
            }
        }
        if self.mod_enabled() {
            let (sum, overflow) = self.mod_accumulator.overflowing_add(self.modulator.frequency);
            self.mod_accumulator = sum;
            if overflow {
                let entry = usize::from(self.mod_table[usize::from(self.mod_position)]);
                if entry == 4 {
                    self.mod_counter = 0;
                } else {
                    self.set_mod_counter(self.mod_counter.wrapping_add(MOD_STEPS[entry]) as u8 & 0x7f);
                }
                self.mod_position = (self.mod_position + 1) & 0x3f;
                self.update_mod_output();
            }
        }
        if self.halt_wave {
            self.wave_position = 0;
        } else if !self.wave_write {
            let modulation = if self.mod_enabled() { self.mod_output } else { 0 };
            let pitch = i32::from(self.volume.frequency) + modulation;
            if pitch > 0 {
                let (sum, overflow) = self.wave_accumulator.overflowing_add(pitch.min(0xffff) as u16);
                self.wave_accumulator = sum;
                if overflow {
                    self.wave_position = (self.wave_position + 1) & 0x3f;
                }
            }
        }
        // The DAC holds its value while the wavetable is writable.
        if !self.wave_write {
            let gain = u32::from(self.volume.gain.min(32));
            let level = u32::from(self.wave[usize::from(self.wave_position)]) * gain;
            self.level = (level * MASTER_VOLUME[usize::from(self.master_volume)] / 1152) as u8;
        }
        self.filtered += (f32::from(self.level) - self.filtered) * LOW_PASS;
        // Fading out, this would end among the denormal numbers and stay there,
        // where each operation takes a hundred cycles.
        if self.filtered < 1e-35 {
            self.filtered = 0.0;
        }
    }

    /// On the APU's scale (see `Mapper::audio_output`).
    pub fn output(&self) -> f32 {
        self.filtered * (FULL_SCALE / 63.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restore_rejects_invalid_audio_indices() {
        use crate::mapper::rejects;
        let mut fds = crate::fds::tests::drive();
        rejects(&mut fds, |s| s.audio.wave_position = 64);
        rejects(&mut fds, |s| s.audio.master_volume = 4);
        rejects(&mut fds, |s| s.audio.mod_position = 64);
        rejects(&mut fds, |s| s.audio.mod_table[63] = 8);
        rejects(&mut fds, |s| s.audio.mod_output = i32::MAX);
    }

    #[test]
    fn a_square_wave_plays_at_the_programmed_pitch_and_volume() {
        let mut a = FdsAudio::default();
        a.write(0x4089, 0x80);
        for i in 0..64 {
            a.write(0x4040 + i, if i < 32 { 63 } else { 0 });
        }
        a.write(0x4089, 0); // full master volume, wavetable locked
        a.write(0x4080, 0x80 | 32); // direct gain 32
        a.write(0x4087, 0x80); // modulator off
        // 64 steps per period: pitch 1024 → 1024/65536 steps per cycle → one
        // period every 4096 cycles.
        a.write(0x4082, 0x00);
        a.write(0x4083, 0x04);
        let mut highs = 0;
        let mut peak = 0f32;
        for _ in 0..4096 * 8 {
            a.clock();
            highs += usize::from(a.level > 0);
            peak = peak.max(a.output());
        }
        assert!((highs as i32 - 4096 * 4).abs() < 64, "half the time high: {highs}");
        assert_eq!(a.level.max(63), 63);
        assert!(peak > FULL_SCALE * 0.8 && peak <= FULL_SCALE, "{peak}");
        // Halting the wave silences it at position 0 (here a high step).
        a.write(0x4083, 0x80);
        a.clock();
        assert_eq!(a.wave_position, 0);
    }

    /// <https://www.nesdev.org/wiki/FDS_audio>: at full volume about 2.4 times as loud
    /// as a 2A03 pulse at volume 15 ("APU Mixer"), and 2/3 of that with $4089 at 1.
    /// Gains above 32 count as 32.
    #[test]
    fn full_volume_has_the_published_ratio_to_the_2a03() {
        let pulse = 95.88 / (8128.0 / 15.0 + 100.0);
        for (gain, master_volume, expected) in [(32, 0, 2.4), (63, 0, 2.4), (16, 0, 1.2), (32, 1, 1.6)] {
            let mut a = FdsAudio::default();
            a.write(0x4089, 0x80);
            (0x4040..0x4080).for_each(|addr| a.write(addr, 63));
            a.write(0x4089, master_volume);
            a.write(0x4080, 0x80 | gain);
            (0..10_000).for_each(|_| a.clock()); // long enough for the 2 kHz low-pass
            let ratio = a.output() / pulse;
            assert!((ratio / expected - 1.0).abs() < 0.05, "gain {gain}, $4089={master_volume}: {ratio}");
        }
    }

    #[test]
    fn a_fading_sound_ends_at_zero_without_denormal_numbers() {
        use crate::Mapper;
        let mut a = FdsAudio { filtered: 63.0, ..FdsAudio::default() };
        // Every step divides the rest by 1.007.
        for cycle in 0..20_000 {
            a.clock();
            assert!(!a.filtered.is_subnormal() && !a.output().is_subnormal(), "cycle {cycle}: {:e}", a.filtered);
        }
        assert_eq!((a.level, a.filtered), (0, 0.0));

        // States of older versions hold what was left over, and still load.
        let mut fds = crate::fds::tests::drive();
        fds.audio.filtered = f32::from_bits(71);
        let state = fds.save_state();
        fds.load_state(&state).unwrap();
        assert!(fds.audio.filtered.is_subnormal());
        fds.audio.clock();
        assert_eq!(fds.audio.filtered, 0.0);
    }

    #[test]
    fn modulation_counter_follows_the_table_and_wraps_at_seven_bits() {
        let mut a = FdsAudio::default();
        a.write(0x4087, 0x80);
        for _ in 0..32 {
            a.write(0x4088, 3); // +4 each step
        }
        a.write(0x4084, 0x80 | 10);
        a.write(0x4085, 60);
        a.write(0x4086, 0xff);
        a.write(0x4087, 0x0f); // run, fastest
        let mut seen = Vec::new();
        for _ in 0..200 {
            a.clock();
            if seen.last() != Some(&a.mod_counter) {
                seen.push(a.mod_counter);
            }
        }
        assert_eq!(&seen[..3], &[60, -64, -60]);
    }
}
