//! <https://www.nesdev.org/wiki/APU_Noise>. Table entries are CPU cycles.

use crate::{
    units::{Divider, Envelope, Length},
    Region,
};

const NTSC: [u16; 16] = [
    4, 8, 16, 32, 64, 96, 128, 160, 202, 254, 380, 508, 762, 1016, 2034, 4068,
];
const PAL: [u16; 16] = [
    4, 8, 14, 30, 60, 88, 118, 148, 188, 236, 354, 472, 708, 944, 1890, 3778,
];

#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct Noise {
    pub(crate) length: Length,
    pub(crate) envelope: Envelope,
    timer: Divider,
    shift: u16,
    rate: u8,
    tap: u8,
}

impl Noise {
    pub(crate) fn reset(&mut self) {
        self.timer = Divider::default();
        self.rate = 0;
        self.envelope.reset();
    }

    pub(crate) fn new() -> Self {
        Self {
            length: Length::default(),
            envelope: Envelope::default(),
            timer: Divider::default(),
            shift: 1,
            rate: 0,
            tap: 1,
        }
    }

    pub(crate) fn write(&mut self, register: u16, value: u8, blocked: bool) {
        match register {
            0 => {
                self.length.set_halt(value & 0x20 != 0);
                self.envelope.configure(value);
            }
            2 => {
                self.rate = value & 15;
                self.tap = if value & 0x80 == 0 { 1 } else { 6 };
            }
            3 => {
                self.length.load(value, blocked);
                self.envelope.start = true;
            }
            _ => {}
        }
    }

    pub(crate) fn tick(&mut self, region: Region) {
        let periods = if region == Region::Pal { &PAL } else { &NTSC };
        if self.timer.tick(periods[self.rate as usize] / 2 - 1) {
            let feedback = (self.shift ^ (self.shift >> self.tap)) & 1;
            self.shift = (self.shift >> 1) | (feedback << 14);
        }
    }

    pub(crate) fn output(&self) -> u8 {
        if self.length.active() && self.shift & 1 == 0 {
            self.envelope.volume()
        } else {
            0
        }
    }
}
