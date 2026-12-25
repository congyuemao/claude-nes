//! NES controller-port devices.

use crate::keyboard::Keyboard;
use crate::ppu::{Ppu, DOTS_PER_LINE, HEIGHT, WIDTH};
use crate::vs::VsPort;
use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum InputDevice {
    #[default]
    Joypad,
    Zapper,
    Vaus,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Default)]
pub(crate) enum Peripheral {
    #[default]
    Joypad,
    Zapper {
        aim: Option<(u8, u8)>,
        trigger: bool,
    },
    Vaus {
        position: u8,
        fire: bool,
        shift: u8,
    },
    /// One side of a Vs. cabinet: a stick, and the lines around it.
    Vs(VsPort),
    /// The Family BASIC keyboard on the expansion port. Port 2 only; the
    /// Famicom's second controller stays connected.
    Keyboard(Keyboard),
}

impl Peripheral {
    /// A newly plugged-in `device`, at rest.
    pub(crate) fn new(device: InputDevice) -> Peripheral {
        match device {
            InputDevice::Joypad => Peripheral::Joypad,
            InputDevice::Zapper => Peripheral::Zapper { aim: None, trigger: false },
            InputDevice::Vaus => Peripheral::Vaus { position: 128, fire: false, shift: 0xff },
        }
    }

    /// Take over what the player does with the same device on another console,
    /// but not how far the game there has got with reading it.
    pub(crate) fn follow(&mut self, other: &Peripheral) {
        match (self, other) {
            (Self::Zapper { aim, trigger }, Self::Zapper { aim: to, trigger: pulled }) => (*aim, *trigger) = (*to, *pulled),
            (Self::Vaus { position, fire, .. }, Self::Vaus { position: to, fire: pressed, .. }) => {
                (*position, *fire) = (*to, *pressed);
            }
            (Self::Keyboard(keys), Self::Keyboard(held)) => keys.hold_the_keys_of(held),
            (Self::Joypad, Self::Joypad) => {}
            // Another device has been plugged in.
            (own, other) => *own = other.clone(),
        }
    }

    /// Aim and trigger of a Zapper (ignored for other devices).
    pub(crate) fn aim_zapper(&mut self, to: Option<(u8, u8)>, pulled: bool) {
        if let Self::Zapper { aim, trigger } = self {
            *aim = to;
            *trigger = pulled;
        }
    }

    /// Knob and button of an Arkanoid controller (ignored for other devices).
    pub(crate) fn turn_vaus(&mut self, to: u8, pressed: bool) {
        if let Self::Vaus { position, fire, .. } = self {
            *position = to;
            *fire = pressed;
        }
    }

    pub(crate) fn device(&self) -> InputDevice {
        match self {
            Self::Joypad | Self::Vs(_) | Self::Keyboard(_) => InputDevice::Joypad,
            Self::Zapper { .. } => InputDevice::Zapper,
            Self::Vaus { .. } => InputDevice::Vaus,
        }
    }

    pub(crate) fn write_strobe(&mut self, value: u8, was_high: bool) {
        if let Self::Keyboard(keyboard) = self {
            keyboard.write(value);
        }
        if let Self::Vaus {
            position, shift, ..
        } = self
        {
            if value & 1 != 0 || was_high {
                *shift = !*position;
            }
        }
    }

    /// The data lines this device drives. The others keep what the bus held.
    pub(crate) fn driven_lines(&self) -> u8 {
        match self {
            Self::Vs(_) => 0xFF,
            _ => 0x1F,
        }
    }

    /// What the Famicom's version of the paddle adds to a read of `port`. It plugs into the
    /// expansion port, next to the two pads, and uses other lines than the NES version: the
    /// button is bit 1 of $4016 and the knob bit 1 of $4017.
    /// https://www.nesdev.org/wiki/Arkanoid_controller
    pub(crate) fn famicom_lines(&self, port: usize, nes_lines: u8) -> u8 {
        match self {
            Self::Vaus { fire, .. } if port == 0 => u8::from(*fire) << 1,
            Self::Vaus { .. } => (nes_lines >> 3) & 2,
            _ => 0,
        }
    }

    // Only serial data waits for a new /OE edge. Fire and light sense are live.
    pub(crate) fn read(&mut self, pad: &mut Controller, ppu: &Ppu, edge: bool, last: u8) -> u8 {
        match self {
            Self::Joypad => {
                if edge {
                    pad.read()
                } else {
                    last
                }
            }
            Self::Keyboard(keyboard) => (if edge { pad.read() } else { last & 1 }) | keyboard.read(),
            Self::Vs(port) => (if edge { pad.read() } else { last & 1 }) | port.lines(ppu.frame_count),
            Self::Zapper { aim, trigger } => {
                let light =
                    aim.is_some_and(|xy| sees_light(xy, ppu.scanline, ppu.output_dot(), ppu.frame_buffer()));
                (u8::from(*trigger) << 4) | (u8::from(!light) << 3)
            }
            Self::Vaus {
                position,
                fire,
                shift,
            } => {
                let serial = if pad.strobe {
                    (!*position >> 7) << 4
                } else if edge {
                    let bit = (*shift >> 7) << 4;
                    *shift = (*shift << 1) | 1;
                    bit
                } else {
                    last & 0x10
                };
                serial | (u8::from(*fire) << 3)
            }
        }
    }
}

/// The knob position that puts the paddle under a pointer at `x` (0-255 in the picture).
/// A real knob covers about 160 of the 256 positions, and the games expect only those:
/// Arkanoid plays with 98 to 242 and sends the paddle to the other side of the field below
/// 32, Arkanoid II plays with 78 to 226, and 255 reads as no paddle at all. In both, the
/// middle of the paddle ends up within a tile of the pointer.
/// https://www.nesdev.org/wiki/Arkanoid_controller
pub fn paddle_position(x: u8) -> u8 {
    (u16::from(x) + 61).clamp(78, 242) as u8
}

static BRIGHT: LazyLock<[bool; 512]> = LazyLock::new(|| {
    let palette = crate::palette::ntsc_palette();
    std::array::from_fn(|i| {
        let rgb = palette[i];
        let (r, g, b) = (rgb >> 16, (rgb >> 8) & 255, rgb & 255);
        299 * r + 587 * g + 114 * b >= 85 * 1000
    })
});

fn sees_light((x, y): (u8, u8), line: u32, output_dot: i32, frame: &[u16]) -> bool {
    const RADIUS: i32 = 3;
    let line_dots = DOTS_PER_LINE as i32;
    let (x, y) = (i32::from(x), i32::from(y));
    let line = line as i32;
    if y >= HEIGHT as i32 || line < y - RADIUS || line > y + RADIUS + 20 {
        return false;
    }
    for py in (y - RADIUS).max(0)..=(y + RADIUS).min(HEIGHT as i32 - 1) {
        for px in (x - RADIUS).max(0)..=(x + RADIUS).min(WIDTH as i32 - 1) {
            // Negative ages still contain last frame's pixels.
            let age = (line - py) * line_dots + output_dot - (px + 1);
            if (0..=20 * line_dots).contains(&age)
                && (px - x).pow(2) + (py - y).pow(2) <= RADIUS * RADIUS
                && BRIGHT[(frame[py as usize * WIDTH + px as usize] & 0x1ff) as usize]
            {
                return true;
            }
        }
    }
    false
}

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
    pub(crate) strobe: bool,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zapper_only_sees_recently_drawn_bright_pixels() {
        let mut frame = vec![0x0f; WIDTH * HEIGHT];
        let aim = (44, 36);
        let pixel = 36 * WIDTH + 47; // three pixels to the right of the aim
        assert!(!sees_light(aim, 36, 48, &frame));
        frame[pixel] = 0x30;
        assert!(!sees_light(aim, 35, 340, &frame));
        assert!(!sees_light(aim, 36, 47, &frame));
        assert!(sees_light(aim, 36, 48, &frame));
        assert!(sees_light(aim, 56, 48, &frame));
        assert!(!sees_light(aim, 56, 49, &frame));
        assert!(!sees_light((43, 36), 36, 48, &frame));
    }

    #[test]
    fn a_pointer_reaches_every_paddle_position_the_games_use_and_no_other() {
        assert_eq!([0, 12, 32, 128, 176, 255].map(paddle_position), [78, 78, 93, 189, 237, 242]);
        assert!((1..=255).all(|x| (0..=1).contains(&(paddle_position(x) - paddle_position(x - 1)))));
    }

    #[test]
    fn zapper_clips_at_frame_edges_and_uses_emphasis() {
        let mut frame = vec![0x0f; WIDTH * HEIGHT];
        let pixel = WIDTH * HEIGHT - 1;
        frame[pixel] = 0x21;
        assert!(sees_light((255, 239), 240, 0, &frame));
        frame[pixel] |= 7 << 6;
        assert!(!sees_light((255, 239), 240, 0, &frame));
        frame[pixel] = 0x30;
        assert!(!sees_light((255, 240), 240, 0, &frame));
        assert!(!sees_light((255, 239), 0, 0, &frame));
    }
}
