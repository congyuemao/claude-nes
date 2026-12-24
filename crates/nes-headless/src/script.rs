//! Scripted input, as given to `--input` and suite `input=` tags:
//! `frame=VALUE;frame=VALUE`. VALUE is controller-1 buttons from
//! A B S(elect) T(start) U D L R (empty releases them), or `K<port>:<knob>[F]`
//! for an Arkanoid controller (knob 0-255, F = fire held).
//!
//! Frames count from 0: the value for frame N is in place while the
//! console runs its (N+1)th frame, and stays until the next change.
//! Anything the script can't mean exactly is an error, not a guess.

use nes_core::{InputDevice, Nes};

use crate::args::whole_number;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    /// Controller 1 buttons.
    Pad(u8),
    /// Arkanoid (Vaus) controller: port, knob position, fire button.
    Knob(usize, u8, bool),
}

impl Input {
    /// The controller port the value belongs to.
    fn port(self) -> usize {
        match self {
            Input::Pad(_) => 0,
            Input::Knob(port, ..) => port,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Script(Vec<(u32, Input)>);

impl Script {
    /// The error lists everything that is wrong, each with the event it is in.
    pub fn parse(text: &str) -> Result<Script, Vec<String>> {
        let mut changes: Vec<(u32, Input)> = Vec::new();
        let mut mistakes = Vec::new();
        for event in text.split(';') {
            match parse_event(event) {
                Ok((frame, input)) => {
                    if changes.iter().any(|&(at, other)| at == frame && other.port() == input.port()) {
                        mistakes.push(format!("\"{event}\": controller {} already has a value for frame {frame}", input.port() + 1));
                    }
                    changes.push((frame, input));
                }
                Err(e) => mistakes.push(format!("\"{event}\": {e}")),
            }
        }
        let on_port_0 = |knob: bool| changes.iter().any(|&(_, i)| i.port() == 0 && matches!(i, Input::Knob(..)) == knob);
        if on_port_0(true) && on_port_0(false) {
            mistakes.push("port 0 can't have a knob and buttons in the same script".into());
        }
        changes.sort_by_key(|&(frame, _)| frame);
        if mistakes.is_empty() {
            Ok(Script(changes))
        } else {
            Err(mistakes)
        }
    }

    /// What is wrong with using this script in a run of `frames` frames.
    pub fn beyond(&self, frames: u32) -> Option<String> {
        let late: Vec<String> = self.0.iter().filter(|&&(at, _)| at >= frames).map(|(at, _)| at.to_string()).collect();
        (!late.is_empty()).then(|| format!("frame {} comes after the last frame of the run ({})", late.join(", "), frames.saturating_sub(1)))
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

fn parse_event(event: &str) -> Result<(u32, Input), String> {
    let (frame, value) = event.split_once('=').ok_or("an event is frame=VALUE")?;
    let frame = whole_number(frame.trim()).ok_or_else(|| format!("\"{}\" is not a frame number", frame.trim()))?;
    Ok((frame, parse_value(value.trim())?))
}

fn parse_value(value: &str) -> Result<Input, String> {
    if let Some(knob) = value.strip_prefix('K') {
        let (port, position) = knob.split_once(':').ok_or("a knob is K<port>:<0-255>[F]")?;
        let (position, fire) = position.strip_suffix('F').map_or((position, false), |p| (p, true));
        let port = match port {
            "0" => 0,
            "1" => 1,
            _ => return Err(format!("\"{port}\" is not a port (0 or 1)")),
        };
        let position =
            whole_number(position).ok_or_else(|| format!("\"{position}\" is not a knob position (0-255)"))?;
        return Ok(Input::Knob(port, position, fire));
    }
    let mut buttons = 0;
    for ch in value.chars() {
        let bit = "ABSTUDLR".find(ch.to_ascii_uppercase()).ok_or_else(|| {
            format!("unknown button '{ch}' (A, B, S = Select, T = Start, U, D, L, R)")
        })?;
        if buttons & (1 << bit) != 0 {
            return Err(format!("button '{ch}' is repeated"));
        }
        buttons |= 1 << bit;
    }
    Ok(Input::Pad(buttons))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_buttons_knobs_and_releases_in_frame_order() {
        let script = Script::parse("60=T;66=;0=K1:197F;30=ab").unwrap();
        assert_eq!(
            script.0,
            vec![
                (0, Input::Knob(1, 197, true)),
                (30, Input::Pad(0x03)),
                (60, Input::Pad(0x08)),
                (66, Input::Pad(0)),
            ]
        );
        assert_eq!(Script::parse("5=K0:100").unwrap().0, vec![(5, Input::Knob(0, 100, false))]);
        assert_eq!(Script::parse("1=UDLRS").unwrap().0, vec![(1, Input::Pad(0xF4))]);
        // Both ports at once, and every knob position.
        assert_eq!(Script::parse("0=K0:0;0=K1:255F;9=K0:7").unwrap().0.len(), 3);
        assert_eq!(Script::parse("0=T;0=K1:5").unwrap().0.len(), 2);
    }

    #[test]
    fn every_bad_event_is_an_error_that_names_it() {
        for (bad, hint) in [
            ("", "frame=VALUE"),
            ("60=T;", "frame=VALUE"),
            ("60", "frame=VALUE"),
            ("x=A", "\"x\" is not a frame"),
            ("=A", "not a frame"),
            ("-1=A", "\"-1\" is not a frame"),
            ("+1=A", "\"+1\" is not a frame"),
            ("4294967296=A", "not a frame"),
            ("1=Q", "'Q'"),
            ("1=A B", "' '"),
            ("1=AA", "repeated"),
            ("1=\u{ff21}", "unknown button"),
            ("1=K", "K<port>"),
            ("1=K0", "K<port>"),
            ("1=K2:5", "\"2\" is not a port"),
            ("1=K:5", "not a port"),
            ("1=K0:", "not a knob position"),
            ("1=K0:256", "\"256\" is not a knob position"),
            ("1=K0:5FF", "\"5F\" is not a knob position"),
            ("1=K0:F", "not a knob position"),
        ] {
            let e = Script::parse(bad).expect_err(bad);
            assert!(e.len() == 1 && e[0].contains(hint), "{bad}: {e:?}");
        }
        assert_eq!(Script::parse("x=A;1=Q;2=B;3=K9:1").unwrap_err().len(), 3);
    }

    #[test]
    fn events_that_contradict_each_other_are_errors() {
        for bad in ["5=A;5=B", "5=A;9=;5=A", "5=K0:1;5=K0:2", "5=K1:1;5=K1:1F"] {
            let e = Script::parse(bad).expect_err(bad);
            assert!(e[0].contains("already has a value for frame 5"), "{e:?}");
        }
        // A knob replaces the controller on its port, so the buttons would do nothing.
        assert!(Script::parse("0=K0:1;5=A").unwrap_err()[0].contains("port 0"));
    }

    #[test]
    fn events_past_the_end_are_noticed() {
        let script = Script::parse("0=A;59=;60=B;90=").unwrap();
        assert_eq!(script.beyond(91), None);
        assert_eq!(script.beyond(60).unwrap(), "frame 60, 90 comes after the last frame of the run (59)");
        assert_eq!(Script::default().beyond(1), None);
    }
}
