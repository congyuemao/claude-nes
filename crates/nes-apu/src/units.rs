//! Building blocks shared by the four waveform channels.

/// A divider with a period of reload + 1 input clocks. Changing the period
/// register does not disturb a count already in progress.
#[derive(serde::Serialize, serde::Deserialize, Default)]
pub(crate) struct Divider(u16);

impl Divider {
    pub(crate) fn tick(&mut self, reload: u16) -> bool {
        if self.0 == 0 {
            self.0 = reload;
            true
        } else {
            self.0 -= 1;
            false
        }
    }

    /// Ticks until the one that expires.
    pub(crate) fn remaining(&self) -> u32 {
        self.0.into()
    }

    /// Tick `ticks` times with a constant period; returns the expiries.
    pub(crate) fn skip(&mut self, reload: u16, ticks: u32) -> u32 {
        let Some(after_first) = ticks.checked_sub(self.remaining() + 1) else {
            self.0 -= ticks as u16;
            return 0;
        };
        let period = u32::from(reload) + 1;
        self.0 = reload - (after_first % period) as u16;
        1 + after_first / period
    }
}

/// <https://www.nesdev.org/wiki/APU_Length_Counter>. The published table
/// includes the last audible half-frame, so a count of zero means silent.
const LENGTHS: [u8; 32] = [
    10, 254, 20, 2, 40, 4, 80, 6, 160, 8, 60, 10, 14, 12, 26, 14, 12, 16, 24, 18, 48, 20, 96, 22,
    192, 24, 72, 26, 16, 28, 32, 30,
];

#[derive(serde::Serialize, serde::Deserialize, Default)]
pub(crate) struct Length {
    count: u8,
    enabled: bool,
    pub(crate) halt: bool,
    /// Halt flag written by the CPU; takes effect after the next APU clock
    /// (blargg 10.len_halt_timing: "write to halt flag is delayed by one clock").
    new_halt: bool,
    /// Pending reload from a $4003/$4007/$400B/$400F write and the count at write time.
    /// Applied after the next clock unless that clock decremented the counter
    /// (blargg 11.len_reload_timing).
    reload_value: u8,
    prev_value: u8,
}

impl Length {
    pub(crate) fn active(&self) -> bool {
        self.count != 0
    }

    pub(crate) fn enable(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.count = 0;
            self.reload_value = 0;
        }
    }

    pub(crate) fn set_halt(&mut self, halt: bool) {
        self.new_halt = halt;
    }

    /// A length register write. The reload waits for `commit`: if the
    /// same APU clock decremented the counter (a half-frame edge that the
    /// write collided with), the reload is dropped (blargg 11.len_reload_timing).
    pub(crate) fn load(&mut self, register: u8) {
        if self.enabled {
            self.reload_value = LENGTHS[(register >> 3) as usize];
            self.prev_value = self.count;
        }
    }

    /// The next `commit` will change something.
    pub(crate) fn pending(&self) -> bool {
        self.reload_value != 0 || self.halt != self.new_halt
    }

    /// Apply pending register writes; called at the end of every APU clock.
    pub(crate) fn commit(&mut self) {
        if self.reload_value != 0 {
            if self.count == self.prev_value {
                self.count = self.reload_value;
            }
            self.reload_value = 0;
        }
        self.halt = self.new_halt;
    }

    pub(crate) fn half_frame(&mut self) {
        if !self.halt {
            self.count = self.count.saturating_sub(1);
        }
    }
}

/// <https://www.nesdev.org/wiki/APU_Envelope>. Constant volume only selects
/// which value drives the DAC. The decay generator continues running.
#[derive(serde::Serialize, serde::Deserialize, Default)]
pub(crate) struct Envelope {
    control: u8,
    decay: u8,
    divider: u8,
    pub(crate) start: bool,
}

impl Envelope {
    pub(crate) fn reset(&mut self) {
        self.decay = 0;
        self.divider = 0;
        self.start = false;
    }

    pub(crate) fn configure(&mut self, value: u8) {
        self.control = value;
    }

    pub(crate) fn quarter_frame(&mut self) {
        let period = self.control & 15;
        if self.start {
            self.start = false;
            self.decay = 15;
            self.divider = period;
        } else if self.divider != 0 {
            self.divider -= 1;
        } else {
            self.divider = period;
            if self.decay != 0 {
                self.decay -= 1;
            } else if self.control & 0x20 != 0 {
                self.decay = 15;
            }
        }
    }

    pub(crate) fn plausible(&self) -> bool {
        self.decay <= 15
    }

    pub(crate) fn volume(&self) -> u8 {
        if self.control & 0x10 != 0 {
            self.control & 15
        } else {
            self.decay
        }
    }
}
