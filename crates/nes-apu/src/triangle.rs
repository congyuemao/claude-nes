//! <https://www.nesdev.org/wiki/APU_Triangle>.

use crate::units::{Divider, Length};

#[derive(serde::Serialize, serde::Deserialize, Default)]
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

    pub(crate) fn write(&mut self, register: u16, value: u8) {
        match register {
            0 => {
                self.control = value & 0x80 != 0;
                self.length.set_halt(self.control);
                self.reload_value = value & 0x7f;
            }
            2 => self.period = (self.period & 0x700) | u16::from(value),
            3 => {
                self.period = (self.period & 0xff) | (u16::from(value & 7) << 8);
                self.length.load(value);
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

    pub(crate) fn plausible(&self) -> bool {
        self.period <= 0x7ff && self.phase <= 31
    }

    fn running(&self) -> bool {
        self.length.active() && self.linear != 0
    }

    pub(crate) fn tick(&mut self) {
        if self.timer.tick(self.period) && self.running() {
            self.phase = (self.phase + 1) & 31;
        }
    }

    /// Ticks that leave the output alone (see `Pulse::quiet_ticks`).
    pub(crate) fn quiet_ticks(&self) -> u32 {
        if self.running() {
            self.timer.remaining()
        } else {
            u32::MAX
        }
    }

    pub(crate) fn skip(&mut self, ticks: u32) {
        let steps = self.timer.skip(self.period, ticks);
        if self.running() {
            self.phase = (u32::from(self.phase) + steps) as u8 & 31;
        }
    }

    pub(crate) fn output(&self) -> u8 {
        // Sequence 15, 14, ..., 0, 0, 1, ..., 15 (nesdev "APU Triangle"). At power-on the
        // sequencer is at step 0, so the DAC idles at 15 - which matters even while the
        // channel is silent, because it shifts the non-linear tnd mix of noise and DMC
        // (blargg apu_mixer tests rely on this). Gating leaves the DAC at its last value.
        if self.phase < 16 {
            15 - self.phase
        } else {
            self.phase - 16
        }
    }
}
