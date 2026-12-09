//! Scripted input, as given to `--input` and suite `input=` tags:
//! `frame=VALUE;frame=VALUE`. VALUE is controller-1 buttons from
//! A B S(elect) T(start) U D L R (empty releases them), or `K<port>:<knob>[F]`
//! for an Arkanoid controller (knob 0-255, F = fire held).
//!
//! Frames count from 0: the value for frame N is in place while the
//! console runs its (N+1)th frame, and stays until the next change.

use nes_core::{InputDevice, Nes};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    /// Controller 1 buttons.
    Pad(u8),
    /// Arkanoid (Vaus) controller: port, knob position, fire button.
    Knob(usize, u8, bool),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Script(Vec<(u32, Input)>);

impl Script {
    pub fn parse(text: &str) -> Script {
        let mut changes = Vec::new();
        for part in text.split(';') {
            let (frame, value) = part.split_once('=').unwrap_or((part, ""));
            let Ok(frame) = frame.trim().parse() else { continue };
            changes.push((frame, parse_value(value.trim())));
        }
        changes.sort_by_key(|&(frame, _)| frame);
        Script(changes)
    }

    pub fn parse_or_empty(text: Option<&str>) -> Script {
        text.map(Script::parse).unwrap_or_default()
    }

    /// Plug in an Arkanoid controller on every port the script turns a knob on.
    pub fn connect_devices(&self, nes: &mut Nes) {
        for &(_, input) in &self.0 {
            if let Input::Knob(port, ..) = input {
                nes.set_device(port, InputDevice::Vaus);
            }
        }
    }

    /// Put each device in its latest scripted state as of `frame`.
    pub fn apply(&self, nes: &mut Nes, frame: u32) {
        let latest = |pick: &dyn Fn(Input) -> bool| {
            self.0.iter().rev().find(|&&(at, input)| at <= frame && pick(input)).map(|&(_, input)| input)
        };
        if let Some(Input::Pad(buttons)) = latest(&|i| matches!(i, Input::Pad(_))) {
            nes.set_buttons(0, buttons);
        }
        for port in 0..2 {
            if let Some(Input::Knob(_, position, fire)) = latest(&|i| matches!(i, Input::Knob(p, ..) if p == port)) {
                nes.set_vaus(port, position, fire);
            }
        }
    }

    /// Connect the devices, then run `frames` frames with the script applied.
    pub fn play(&self, nes: &mut Nes, frames: u32) {
        self.connect_devices(nes);
        for frame in 0..frames {
            self.apply(nes, frame);
            nes.run_frame();
        }
    }
}

fn parse_value(value: &str) -> Input {
    if let Some(knob) = value.strip_prefix('K') {
        let fire = knob.ends_with('F');
        let (port, position) = knob.trim_end_matches('F').split_once(':').unwrap_or((knob, ""));
        return Input::Knob(port.parse().unwrap_or(0), position.parse().unwrap_or(0), fire);
    }
    let mut buttons = 0;
    for ch in value.bytes() {
        if let Some(bit) = b"ABSTUDLR".iter().position(|&b| b == ch.to_ascii_uppercase()) {
            buttons |= 1 << bit;
        }
    }
    Input::Pad(buttons)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_buttons_knobs_and_releases_in_frame_order() {
        let script = Script::parse("60=T;66=;0=K1:197F;30=ab;x=A");
        assert_eq!(
            script.0,
            vec![
                (0, Input::Knob(1, 197, true)),
                (30, Input::Pad(0x03)),
                (60, Input::Pad(0x08)),
                (66, Input::Pad(0)),
            ]
        );
        assert_eq!(Script::parse("5=K0:100").0, vec![(5, Input::Knob(0, 100, false))]);
        assert_eq!(Script::parse("1=UDLRS").0, vec![(1, Input::Pad(0xF4))]);
    }
}
