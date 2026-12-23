//! Standalone NEC µPD7755/7756 speech sequencer used on Jaleco boards.
//! The optional miscellaneous ROM is a dump of the chip's internal mask ROM.
use crate::{RomInfo, Timing};

// Magnitudes of the chip's 8 positive ADPCM steps in each of its 16 states.
// The other half of the 4-bit code space has the opposite sign.
const DELTA: [[i16; 8]; 16] = [
    [0, 0, 1, 2, 3, 5, 7, 10],
    [0, 1, 2, 3, 4, 6, 8, 13],
    [0, 1, 2, 4, 5, 7, 10, 15],
    [0, 1, 3, 4, 6, 9, 13, 19],
    [0, 2, 3, 5, 8, 11, 15, 23],
    [0, 2, 4, 7, 10, 14, 19, 29],
    [0, 3, 5, 8, 12, 16, 22, 33],
    [1, 4, 7, 10, 15, 20, 29, 43],
    [1, 4, 8, 13, 18, 25, 35, 53],
    [1, 6, 10, 16, 22, 31, 43, 64],
    [2, 7, 12, 19, 27, 37, 51, 76],
    [2, 9, 16, 24, 34, 46, 64, 96],
    [3, 11, 19, 29, 41, 57, 79, 117],
    [4, 13, 24, 36, 50, 69, 96, 143],
    [4, 16, 29, 44, 62, 85, 118, 175],
    [6, 20, 36, 54, 76, 104, 144, 214],
];

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Speech {
    #[serde(skip)]
    rom: Vec<u8>,
    cpu_hz: u32,
    fraction: u32,
    wait: u32,
    offset: usize,
    remaining: u16,
    low_nibble: bool,
    interval: u32,
    repeat: u8,
    repeat_at: usize,
    level: i16,
    step: i16,
    reset: bool,
    settling: u8,
    start: bool,
    track: u8,
    playing: bool,
    first_block: bool,
}
impl Speech {
    pub(super) fn attach_rom(
        saved: &mut Option<Self>,
        live: &mut Option<Self>,
    ) -> Result<(), String> {
        match (saved, live) {
            (Some(saved), Some(live)) => {
                if saved.cpu_hz != live.cpu_hz || saved.fraction >= live.cpu_hz
                    || !(0..16).contains(&saved.step) || !(-256..=255).contains(&saved.level)
                    || saved.remaining > 256 || saved.repeat > 8
                    || saved.repeat_at > live.rom.len()
                    // A missing track may have left an unused 16-bit ROM pointer plus one.
                    || saved.offset > live.rom.len().max(65536)
                    || saved.playing && saved.offset > live.rom.len()
                {
                    return Err("Invalid speech decoder state".into());
                }
                saved.rom = std::mem::take(&mut live.rom);
            }
            (None, None) => {}
            _ => return Err("Speech chip configuration differs".into()),
        }
        Ok(())
    }

    pub fn new(i: &RomInfo) -> Option<Self> {
        if !matches!(i.mapper, 18 | 72 | 86 | 92)
            || (i.mapper == 86 && i.submapper != 0)
            || i.misc_rom.get(1..5) != Some(&[0x5a, 0xa5, 0x69, 0x55])
        {
            return None;
        }
        let cpu_hz = match i.timing {
            Timing::Pal => 1_662_607,
            Timing::Dendy => 1_773_448,
            _ => 1_789_773,
        };
        Some(Self {
            rom: i.misc_rom.clone(),
            cpu_hz,
            fraction: 0,
            wait: 0,
            offset: 0,
            remaining: 0,
            low_nibble: false,
            interval: 0,
            repeat: 0,
            repeat_at: 0,
            level: 0,
            step: 0,
            reset: false,
            settling: 0,
            start: false,
            track: 0,
            playing: false,
            first_block: true,
        })
    }
    pub fn pins(&mut self, track: u8, reset: bool, start: bool) {
        if reset {
            self.stop();
        }
        if self.reset && !reset {
            self.settling = 23;
        }
        self.reset = reset;
        self.start = start;
        self.track = track;
    }
    fn begin(&mut self) {
        if self.track > self.rom[0] {
            return;
        }
        let pos = 5 + 2 * usize::from(self.track);
        let Some(pair) = self.rom.get(pos..pos + 2) else {
            return;
        };
        self.offset = usize::from(u16::from_be_bytes([pair[0], pair[1]])) + 1;
        self.first_block = true;
        self.playing = self.offset < self.rom.len();
        self.remaining = 0;
        self.repeat = 0;
        self.level = 0;
        self.step = 0;
        self.wait = 290; // internal address lookup, in 640 kHz oscillator clocks
    }
    fn stop(&mut self) {
        self.playing = false;
        self.level = 0;
    }
    fn advance(&mut self) {
        if self.remaining != 0 {
            let Some(&byte) = self.rom.get(self.offset) else {
                self.stop();
                return;
            };
            let code = if self.low_nibble {
                byte & 15
            } else {
                byte >> 4
            };
            self.remaining -= 1;
            if self.low_nibble || self.remaining == 0 {
                self.offset += 1;
            }
            self.low_nibble = !self.low_nibble;
            let magnitude = usize::from(code & 7);
            let change = DELTA[self.step as usize][magnitude];
            self.level =
                (self.level + if code & 8 == 0 { change } else { -change }).clamp(-256, 255);
            self.step = (self.step + [-1, -1, 0, 0, 1, 2, 2, 3][magnitude]).clamp(0, 15);
            self.wait = self.interval;
            return;
        }
        if self.repeat != 0 {
            self.offset = self.repeat_at;
            self.repeat -= 1;
        }
        let Some(&command) = self.rom.get(self.offset) else {
            self.stop();
            return;
        };
        self.offset += 1;
        let end = command == 0 && !self.first_block;
        self.first_block &= command == 0;
        match command {
            0 if end => self.stop(),
            0..=63 => {
                self.level = 0;
                self.step = 0;
                self.wait = 1024 * (u32::from(command) + 1);
            }
            64..=191 => {
                self.remaining = if command & 128 == 0 {
                    256
                } else {
                    let Some(&n) = self.rom.get(self.offset) else {
                        self.stop();
                        return;
                    };
                    self.offset += 1;
                    u16::from(n) + 1
                };
                self.low_nibble = false;
                self.interval = 4 * (u32::from(command & 63) + 1);
                self.wait = 36;
            }
            _ => {
                self.repeat = (command & 7) + 1;
                self.repeat_at = self.offset;
                self.wait = 36;
            }
        }
    }
    pub fn clock(&mut self) {
        if self.reset {
            return;
        }
        if self.settling != 0 {
            self.settling -= 1;
            return;
        }
        if !self.playing {
            if self.start {
                self.begin();
            } else {
                return;
            }
        }
        self.fraction += 640_000;
        if self.fraction >= self.cpu_hz {
            self.fraction -= self.cpu_hz;
            self.wait = self.wait.saturating_sub(1);
            if self.wait == 0 && self.playing {
                self.advance();
            }
        }
    }
    pub fn output(&self) -> f32 {
        // Approximate board gain: the full signed 9-bit DAC spans about two APU pulses.
        f32::from(self.level) * (0.15 / 256.0)
    }
}

#[test]
fn invalid_adpcm_step_does_not_detach_the_rom() {
    let mut i = super::tests::info(18, 0, 2, 1);
    i.misc_rom = vec![0, 0x5a, 0xa5, 0x69, 0x55];
    let mut live = Speech::new(&i);
    let mut saved = Speech::new(&i);
    saved.as_mut().unwrap().step = -1;
    assert!(Speech::attach_rom(&mut saved, &mut live).is_err());
    assert_eq!(live.unwrap().rom, i.misc_rom);
}
