//! Standard NES controller (4021 shift register).

pub const BUTTON_A: u8 = 0x01;
pub const BUTTON_B: u8 = 0x02;
pub const BUTTON_SELECT: u8 = 0x04;
pub const BUTTON_START: u8 = 0x08;
pub const BUTTON_UP: u8 = 0x10;
pub const BUTTON_DOWN: u8 = 0x20;
pub const BUTTON_LEFT: u8 = 0x40;
pub const BUTTON_RIGHT: u8 = 0x80;

#[derive(serde::Serialize, serde::Deserialize, Clone, Default)]
pub struct Controller {
    /// Currently held buttons (bit order A, B, Select, Start, Up, Down, Left, Right).
    pub buttons: u8,
    shift: u8,
    strobe: bool,
}

impl Controller {
    pub fn write_strobe(&mut self, value: u8) {
        let high = value & 1 != 0;
        if high || self.strobe {
            self.shift = self.buttons;
        }
        self.strobe = high;
    }

    /// Returns the next serial bit (bit 0); after 8 reads an official controller returns 1s.
    pub fn read(&mut self) -> u8 {
        if self.strobe {
            return self.buttons & 1;
        }
        let bit = self.shift & 1;
        self.shift = (self.shift >> 1) | 0x80;
        bit
    }
}
