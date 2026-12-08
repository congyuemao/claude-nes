//! <https://www.nesdev.org/wiki/APU_Triangle>.

use crate::units::{Divider, Length};

#[derive(Default)]
pub(crate) struct Triangle {
    pub(crate) length: Length,
    period: u16,
    timer: Divider,
    phase: u8,
    linear: u8,
    reload_value: u8,
    reload: bool,
    /// Linear counter control flag (same bit as length halt, but takes effect immediately).
    control: bool,
}

impl Triangle {
    pub(crate) fn reset(&mut self) {
        self.timer = Divider::default();
        self.linear = 0;
        self.reload = false;
    }

    pub(crate) fn write(&mut self, register: u16, value: u8, blocked: bool) {
        match register {
            0 => {
                self.control = value & 0x80 != 0;
                self.length.set_halt(self.control);
                self.reload_value = value & 0x7f;
            }
            2 => self.period = (self.period & 0x700) | u16::from(value),
            3 => {
                self.period = (self.period & 0xff) | (u16::from(value & 7) << 8);
                self.length.load(value, blocked);
                self.reload = true;
            }
            _ => {}
        }
    }

    pub(crate) fn quarter_frame(&mut self) {
        if self.reload {
            self.linear = self.reload_value;
        } else {
            self.linear = self.linear.saturating_sub(1);
        }
        if !self.control {
            self.reload = false;
        }
    }

    pub(crate) fn tick(&mut self) {
        if self.timer.tick(self.period) && self.length.active() && self.linear != 0 {
            self.phase = (self.phase + 1) & 31;
        }
    }

    pub(crate) fn output(&self) -> u8 {
        // State zero is the zero immediately before the ascending ramp.
        // Gating the sequencer leaves the DAC at its last value.
        if self.phase < 16 {
            self.phase
        } else {
            31 - self.phase
        }
    }
}
