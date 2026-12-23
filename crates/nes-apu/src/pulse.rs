//! <https://www.nesdev.org/wiki/APU_Pulse> and <https://www.nesdev.org/wiki/APU_Sweep>.

use crate::units::{Divider, Envelope, Length};

// Bit n gives the output on the nth sequencer step after a phase reset.
const DUTY: [u8; 4] = [0b0000_0010, 0b0000_0110, 0b0001_1110, 0b1111_1001];

#[derive(serde::Serialize, serde::Deserialize, Default)]
pub(crate) struct Pulse {
    pub(crate) length: Length,
    pub(crate) envelope: Envelope,
    timer: Divider,
    period: u16,
    phase: u8,
    duty: u8,
    sweep: u8,
    sweep_count: u8,
    sweep_reload: bool,
    ones_complement: bool,
}

impl Pulse {
    pub(crate) fn reset(&mut self) {
        self.timer = Divider::default();
        self.phase = 0;
        self.sweep_count = 0;
        self.sweep_reload = false;
        self.envelope.reset();
    }

    pub(crate) fn new(ones_complement: bool) -> Self {
        Self {
            ones_complement,
            ..Self::default()
        }
    }

    pub(crate) fn write(&mut self, register: u16, value: u8) {
        match register {
            0 => {
                self.envelope.configure(value);
                self.length.set_halt(value & 0x20 != 0);
                self.duty = value >> 6;
            }
            1 => {
                self.sweep = value;
                self.sweep_reload = true;
            }
            2 => self.period = (self.period & 0x700) | u16::from(value),
            3 => {
                self.period = (self.period & 0xff) | (u16::from(value & 7) << 8);
                self.length.load(value);
                self.envelope.start = true;
                self.phase = 0; // Phase resets, but the current timer countdown survives.
            }
            _ => unreachable!(),
        }
    }

    fn target(&self) -> u16 {
        let delta = self.period >> (self.sweep & 7);
        if self.sweep & 8 == 0 {
            self.period + delta
        } else {
            self.period
                .saturating_sub(delta + u16::from(self.ones_complement))
        }
    }

    fn muted(&self) -> bool {
        self.period < 8 || self.target() > 0x7ff
    }

    pub(crate) fn half_frame(&mut self) {
        self.length.half_frame();
        if self.sweep_count == 0 && self.sweep & 0x80 != 0 && self.sweep & 7 != 0 && !self.muted() {
            self.period = self.target();
        }
        if self.sweep_count == 0 || self.sweep_reload {
            self.sweep_count = (self.sweep >> 4) & 7;
            self.sweep_reload = false;
        } else {
            self.sweep_count -= 1;
        }
    }

    pub(crate) fn tick(&mut self) {
        if self.timer.tick(self.period) {
            self.phase = (self.phase + 1) & 7;
        }
    }

    pub(crate) fn plausible(&self) -> bool {
        self.period <= 0x7ff && self.phase <= 7 && self.duty <= 3 && self.envelope.plausible()
    }

    /// Ticks that leave the output alone: until the next step of the sequencer
    /// if the channel can be heard, else any number.
    pub(crate) fn quiet_ticks(&self) -> u32 {
        if self.length.active() && self.envelope.volume() != 0 && !self.muted() {
            self.timer.remaining()
        } else {
            u32::MAX
        }
    }

    pub(crate) fn skip(&mut self, ticks: u32) {
        let steps = self.timer.skip(self.period, ticks);
        self.phase = (u32::from(self.phase) + steps) as u8 & 7;
    }

    pub(crate) fn output(&self) -> u8 {
        if self.length.active()
            && !self.muted()
            && DUTY[self.duty as usize] & (1 << self.phase) != 0
        {
            self.envelope.volume()
        } else {
            0
        }
    }
}
