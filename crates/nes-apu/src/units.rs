//! Building blocks shared by the four waveform channels.

/// A divider with a period of reload + 1 input clocks. Changing the period
/// register does not disturb a count already in progress.
#[derive(Default)]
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
}

/// <https://www.nesdev.org/wiki/APU_Length_Counter>. The published table
/// includes the last audible half-frame, so a count of zero means silent.
const LENGTHS: [u8; 32] = [
    10, 254, 20, 2, 40, 4, 80, 6, 160, 8, 60, 10, 14, 12, 26, 14, 12, 16, 24, 18, 48, 20, 96, 22,
    192, 24, 72, 26, 16, 28, 32, 30,
];

#[derive(Default)]
pub(crate) struct Length {
    count: u8,
    enabled: bool,
    pub(crate) halt: bool,
}

impl Length {
    pub(crate) fn active(&self) -> bool {
        self.count != 0
    }

    pub(crate) fn enable(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.count = 0;
        }
    }

    pub(crate) fn load(&mut self, register: u8, blocked: bool) {
        if self.enabled && !blocked {
            self.count = LENGTHS[(register >> 3) as usize];
        }
    }

    pub(crate) fn half_frame(&mut self) {
        if !self.halt {
            self.count = self.count.saturating_sub(1);
        }
    }
}

/// <https://www.nesdev.org/wiki/APU_Envelope>. Constant volume only selects
/// which value drives the DAC. The decay generator continues running.
#[derive(Default)]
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

    pub(crate) fn volume(&self) -> u8 {
        if self.control & 0x10 != 0 {
            self.control & 15
        } else {
            self.decay
        }
    }
}
