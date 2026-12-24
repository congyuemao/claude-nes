//! Keyboard and SDL gamepad state are sampled together at frame boundaries.

use nes_core::{
    BUTTON_A, BUTTON_B, BUTTON_DOWN, BUTTON_LEFT, BUTTON_RIGHT, BUTTON_SELECT, BUTTON_START,
    BUTTON_UP,
};
use sdl3::gamepad::{Button, Gamepad};
use sdl3::joystick::JoystickId;
use sdl3::keyboard::{KeyboardState, Mod, Scancode};
use sdl3::{GamepadSubsystem, Sdl};

pub const HELP: &str = "\
P1  Arrows move, X = A, Z = B, Enter = Start, either Shift = Select
P2  I/J/K/L move, N = A, M = B, Space = Start, right Ctrl = Select
F6 cycles P2 through controller, Zapper and Arkanoid paddle. Aim or turn with the mouse, left click to fire.
Pads  D-pad moves, east = A, south = B (Nintendo layout), Start / Back = Start / Select
Esc quits, P pauses, Ctrl+R resets, hold Tab for 4x (muted)
1–4 select a state slot (default 1), F5 saves, F8 loads
With a game open, drop a .state or .state1–.state4 file to load it.
Drop a .sav or .srm to replace the battery save and reset. The previous .sav is kept as .sav.bak (.bak2, ...).
If another window saved the same game first, this one saves to \"Game.nes (copy 1).sav\". Drop that file to go on from it.
In-game saves that a loaded state replaces are kept as \"Game.nes (replaced 1).sav\" (the newest) to 5.
F7 turns the Famicom Disk System disk to its next side (sides also change automatically when a game asks)
F9 toggles the NTSC composite filter. F11 or Alt+Enter toggles fullscreen. Drop a .nes or .fds file to open it. F1 shows controls.";

pub fn alt(keymod: Mod) -> bool {
    keymod.intersects(Mod::LALTMOD | Mod::RALTMOD)
}

pub fn ctrl(keymod: Mod) -> bool {
    keymod.intersects(Mod::LCTRLMOD | Mod::RCTRLMOD)
}

const KEYS: [&[(Scancode, u8)]; 2] = [
    &[
        (Scancode::Up, BUTTON_UP),
        (Scancode::Down, BUTTON_DOWN),
        (Scancode::Left, BUTTON_LEFT),
        (Scancode::Right, BUTTON_RIGHT),
        (Scancode::X, BUTTON_A),
        (Scancode::Z, BUTTON_B),
        (Scancode::Return, BUTTON_START),
        (Scancode::LShift, BUTTON_SELECT),
        (Scancode::RShift, BUTTON_SELECT),
    ],
    &[
        (Scancode::I, BUTTON_UP),
        (Scancode::K, BUTTON_DOWN),
        (Scancode::J, BUTTON_LEFT),
        (Scancode::L, BUTTON_RIGHT),
        (Scancode::N, BUTTON_A),
        (Scancode::M, BUTTON_B),
        (Scancode::Space, BUTTON_START),
        (Scancode::RCtrl, BUTTON_SELECT),
    ],
];

const PAD: &[(Button, u8)] = &[
    (Button::East, BUTTON_A),
    (Button::South, BUTTON_B),
    (Button::Start, BUTTON_START),
    (Button::Back, BUTTON_SELECT),
    (Button::DPadUp, BUTTON_UP),
    (Button::DPadDown, BUTTON_DOWN),
    (Button::DPadLeft, BUTTON_LEFT),
    (Button::DPadRight, BUTTON_RIGHT),
];

pub struct Input {
    subsystem: Option<GamepadSubsystem>,
    ports: [Option<(JoystickId, Gamepad)>; 2],
}

impl Input {
    pub fn new(sdl: &Sdl) -> Self {
        let subsystem = sdl
            .gamepad()
            .map_err(|e| log!("SDL gamepads: {e}"))
            .ok();
        let mut input = Self {
            subsystem,
            ports: [None, None],
        };
        input.refresh();
        input
    }

    // Retain connected pads in their original ports. If a port frees up, a
    // third connected pad can take it without needing to reconnect.
    pub fn refresh(&mut self) {
        let Some(subsystem) = &self.subsystem else {
            return;
        };
        for port in &mut self.ports {
            if port.as_ref().is_some_and(|(_, pad)| !pad.connected()) {
                *port = None;
            }
        }
        let ids = match subsystem.gamepads() {
            Ok(ids) => ids,
            Err(e) => {
                log!("Enumerating gamepads: {e}");
                return;
            }
        };
        for id in ids {
            if self.ports.iter().flatten().any(|(used, _)| *used == id) {
                continue;
            }
            let Some(port) = self.ports.iter_mut().find(|p| p.is_none()) else {
                break;
            };
            match subsystem.open(id) {
                Ok(pad) => *port = Some((id, pad)),
                Err(e) => log!("Opening gamepad: {e}"),
            }
        }
    }

    pub fn buttons(&self, keyboard: &KeyboardState) -> [u8; 2] {
        std::array::from_fn(|port| {
            let held = |key| keyboard.is_scancode_pressed(key);
            let mut bits = 0;
            for &(key, button) in KEYS[port] {
                // Alt+Enter belongs to the window, not the controller.
                let fullscreen =
                    key == Scancode::Return && (held(Scancode::LAlt) || held(Scancode::RAlt));
                if held(key) && !fullscreen {
                    bits |= button;
                }
            }
            if let Some((_, pad)) = &self.ports[port] {
                for &(key, button) in PAD {
                    if pad.button(key) {
                        bits |= button;
                    }
                }
            }
            for pair in [BUTTON_UP | BUTTON_DOWN, BUTTON_LEFT | BUTTON_RIGHT] {
                if bits & pair == pair {
                    bits &= !pair;
                }
            }
            bits
        })
    }
}
