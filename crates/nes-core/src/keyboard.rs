//! The Family BASIC keyboard (HVC-007) on the Famicom's expansion port: 72
//! keys in a matrix of nine rows and two columns of four, read at `$4017`
//! next to the second controller. Its tape recorder is not emulated.
//! Reference: NESdev wiki, "Family BASIC Keyboard".
//!
//! A key's number is its place in the matrix: row × 8 + column × 4 + n, where
//! the key is read as bit n + 1 of `$4017`.

use crate::controller::Peripheral;
use crate::Nes;

/// What is printed on the keys, by number. Letters and digits as they are.
#[rustfmt::skip]
pub const KEY_NAMES: [&str; 72] = [
    // $4017 bit 1, 2, 3, 4 of column 0, then of column 1.
    "F8", "RETURN", "[", "]",         "KANA", "RSHIFT", "YEN", "STOP",
    "F7", "@", ":", ";",              "_", "/", "-", "^",
    "F6", "O", "L", "K",              ".", ",", "P", "0",
    "F5", "I", "U", "J",              "M", "N", "9", "8",
    "F4", "Y", "G", "H",              "B", "V", "7", "6",
    "F3", "T", "R", "D",              "F", "C", "5", "4",
    "F2", "W", "S", "A",              "X", "Z", "E", "3",
    "F1", "ESC", "Q", "CTR",          "LSHIFT", "GRPH", "1", "2",
    "CLR HOME", "UP", "RIGHT", "LEFT", "DOWN", "SPACE", "DEL", "INS",
];

/// The number of the key with this name (see `KEY_NAMES`).
pub fn key_number(name: &str) -> Option<u8> {
    KEY_NAMES.iter().position(|&key| key == name).map(|i| i as u8)
}

/// A key of a PC keyboard that stands for one of the Famicom's.
pub struct PcKey {
    /// `KeyboardEvent.code` in a browser: the place of the key, not its letter.
    pub code: &'static str,
    /// The same as a USB usage ID, which is what SDL calls a scancode.
    pub usage: u8,
    /// The Famicom key's name (see `KEY_NAMES`).
    pub name: &'static str,
}

const fn pc(code: &'static str, usage: u8, name: &'static str) -> PcKey {
    PcKey { code, usage, name }
}

/// Which PC key stands for which Famicom key. The keys are where they were:
/// a Japanese PC keyboard has the same layout, so on others `@` is right of P
/// whatever is printed there. Keys that only a Japanese keyboard has are
/// also elsewhere.
#[rustfmt::skip]
pub const PC_KEYS: &[PcKey] = &[
    pc("KeyA", 4, "A"), pc("KeyB", 5, "B"), pc("KeyC", 6, "C"), pc("KeyD", 7, "D"), pc("KeyE", 8, "E"),
    pc("KeyF", 9, "F"), pc("KeyG", 10, "G"), pc("KeyH", 11, "H"), pc("KeyI", 12, "I"), pc("KeyJ", 13, "J"),
    pc("KeyK", 14, "K"), pc("KeyL", 15, "L"), pc("KeyM", 16, "M"), pc("KeyN", 17, "N"), pc("KeyO", 18, "O"),
    pc("KeyP", 19, "P"), pc("KeyQ", 20, "Q"), pc("KeyR", 21, "R"), pc("KeyS", 22, "S"), pc("KeyT", 23, "T"),
    pc("KeyU", 24, "U"), pc("KeyV", 25, "V"), pc("KeyW", 26, "W"), pc("KeyX", 27, "X"), pc("KeyY", 28, "Y"),
    pc("KeyZ", 29, "Z"),
    pc("Digit1", 30, "1"), pc("Digit2", 31, "2"), pc("Digit3", 32, "3"), pc("Digit4", 33, "4"),
    pc("Digit5", 34, "5"), pc("Digit6", 35, "6"), pc("Digit7", 36, "7"), pc("Digit8", 37, "8"),
    pc("Digit9", 38, "9"), pc("Digit0", 39, "0"),
    pc("Minus", 45, "-"), pc("Equal", 46, "^"), pc("IntlYen", 137, "YEN"), pc("Backquote", 53, "YEN"),
    pc("BracketLeft", 47, "@"), pc("BracketRight", 48, "["),
    pc("Semicolon", 51, ";"), pc("Quote", 52, ":"), pc("Backslash", 49, "]"),
    // The same key on keyboards with a tall Enter, where only browsers call it Backslash.
    pc("Backslash", 50, "]"),
    pc("Comma", 54, ","), pc("Period", 55, "."), pc("Slash", 56, "/"),
    pc("IntlRo", 135, "_"), pc("IntlBackslash", 100, "_"), pc("NumpadSubtract", 86, "_"),
    pc("Enter", 40, "RETURN"), pc("NumpadEnter", 88, "RETURN"), pc("Space", 44, "SPACE"), pc("Escape", 41, "ESC"),
    pc("ShiftLeft", 225, "LSHIFT"), pc("ShiftRight", 229, "RSHIFT"),
    pc("ControlLeft", 224, "CTR"), pc("ControlRight", 228, "CTR"),
    pc("AltLeft", 226, "GRPH"), pc("AltRight", 230, "KANA"), pc("KanaMode", 136, "KANA"),
    // DEL deletes to the left, as Backspace does.
    pc("Backspace", 42, "DEL"), pc("Delete", 76, "DEL"), pc("Insert", 73, "INS"), pc("Home", 74, "CLR HOME"),
    pc("End", 77, "STOP"), pc("Pause", 72, "STOP"),
    pc("ArrowRight", 79, "RIGHT"), pc("ArrowLeft", 80, "LEFT"), pc("ArrowDown", 81, "DOWN"), pc("ArrowUp", 82, "UP"),
    pc("F1", 58, "F1"), pc("F2", 59, "F2"), pc("F3", 60, "F3"), pc("F4", 61, "F4"),
    pc("F5", 62, "F5"), pc("F6", 63, "F6"), pc("F7", 64, "F7"), pc("F8", 65, "F8"),
];

/// The key number for a browser's `KeyboardEvent.code`.
pub fn key_for_code(code: &str) -> Option<u8> {
    PC_KEYS.iter().find(|key| key.code == code).and_then(|key| key_number(key.name))
}

/// The key number for a USB usage ID, i.e. an SDL scancode.
pub fn key_for_usage(usage: u8) -> Option<u8> {
    PC_KEYS.iter().find(|key| key.usage == usage).and_then(|key| key_number(key.name))
}

/// The key that types `character`, and whether with SHIFT. Knows capital
/// letters (small ones type the same), the signs on the keys, and `\n` for
/// RETURN. For typing prepared text.
pub fn key_for_char(character: char) -> Option<(u8, bool)> {
    const SHIFTED: [(char, &str); 15] = [
        ('!', "1"), ('"', "2"), ('#', "3"), ('$', "4"), ('%', "5"), ('&', "6"), ('\'', "7"), ('(', "8"),
        (')', "9"), ('=', "-"), ('+', ";"), ('*', ":"), ('<', ","), ('>', "."), ('?', "/"),
    ];
    if let Some(&(_, name)) = SHIFTED.iter().find(|&&(sign, _)| sign == character) {
        return Some((key_number(name)?, true));
    }
    let key = match character {
        '\n' => key_number("RETURN"),
        ' ' => key_number("SPACE"),
        '\u{A5}' => key_number("YEN"),
        _ => key_number(character.to_ascii_uppercase().encode_utf8(&mut [0; 4])),
    };
    Some((key?, false))
}

/// Games that cannot be used without the keyboard: a NES 2.0 header can name
/// it (Default Expansion Device $23), known iNES 1.0 dumps are listed by
/// their CRC32.
pub(crate) fn wanted(header: &[u8], crc32: u32) -> bool {
    let nes2 = header[7] & 0x0C == 0x08;
    if nes2 {
        header[15] == 0x23
    } else {
        // Family BASIC v2.1a and V3, and Playbox BASIC
        matches!(crc32, 0x8950_37BC | 0xB253_0AFC | 0xACB8_FE86)
    }
}

impl Nes {
    /// Plug the Family BASIC keyboard into the expansion port, or take it out.
    /// The second controller stays usable beside it. A Zapper or paddle on
    /// port 2 has to go, and connecting one of those removes the keyboard.
    /// Games known to need the keyboard start with it.
    pub fn connect_keyboard(&mut self, connect: bool) {
        // A cabinet has no expansion port.
        if connect != self.keyboard_connected() && self.vs.is_none() {
            self.peripherals[1] = if connect { Peripheral::Keyboard(Keyboard::default()) } else { Peripheral::Joypad };
        }
    }

    pub fn keyboard_connected(&self) -> bool {
        matches!(self.peripherals[1], Peripheral::Keyboard(_))
    }

    /// Hold or release a key of the Family BASIC keyboard, by its number (see
    /// `KEY_NAMES`, and `key_for_code` or `key_for_usage` for a PC's keys).
    pub fn set_key(&mut self, key: u8, pressed: bool) {
        if let Peripheral::Keyboard(keyboard) = &mut self.peripherals[1] {
            keyboard.set_key(key, pressed);
        }
    }

    /// Release all keys, for example when the window loses the focus.
    pub fn release_keys(&mut self) {
        if let Peripheral::Keyboard(keyboard) = &mut self.peripherals[1] {
            keyboard.release_all();
        }
    }

    /// The keyboard belongs to the host: a loaded state neither presses keys
    /// nor unplugs it, unless it brings another device.
    pub(crate) fn keep_keyboard(&self, port: &mut Peripheral) {
        if let Peripheral::Keyboard(live) = &self.peripherals[1] {
            match port {
                Peripheral::Keyboard(saved) => saved.hold_the_keys_of(live),
                Peripheral::Joypad => *port = Peripheral::Keyboard(live.clone()),
                _ => {}
            }
        }
    }
}

const ROWS: u8 = 10;

#[derive(serde::Serialize, serde::Deserialize, Clone, Default)]
pub(crate) struct Keyboard {
    /// The row being read, 0 to 9. The last one has no keys.
    row: u8,
    /// The three lines written to `$4016`: reset, column, enable.
    lines: u8,
    /// Keys held down, one byte per row. They are the host's, and stay as
    /// they are when a state is loaded.
    #[serde(skip)]
    held: [u8; 9],
}

impl Keyboard {
    pub(crate) fn set_key(&mut self, key: u8, pressed: bool) {
        if let Some(row) = self.held.get_mut(usize::from(key / 8)) {
            let bit = 1 << (key % 8);
            *row = if pressed { *row | bit } else { *row & !bit };
        }
    }

    pub(crate) fn release_all(&mut self) {
        self.held = [0; 9];
    }

    pub(crate) fn hold_the_keys_of(&mut self, other: &Keyboard) {
        self.held = other.held;
    }

    /// A write to `$4016` reached the port.
    pub(crate) fn write(&mut self, value: u8) {
        if value & 1 != 0 {
            self.row = 0;
        } else if self.lines & 2 != 0 && value & 2 == 0 {
            // Back from the second column: the next row.
            self.row = if self.row < ROWS - 1 { self.row + 1 } else { 0 };
        }
        self.lines = value & 7;
    }

    /// Bits 1-4 of `$4017`. A held key reads as 0.
    pub(crate) fn read(&self) -> u8 {
        if self.lines & 4 == 0 {
            return 0;
        }
        let row = self.held.get(usize::from(self.row)).copied().unwrap_or(0);
        let keys = if self.lines & 2 != 0 { row >> 4 } else { row & 0x0F };
        (!keys & 0x0F) << 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{InputDevice, BUTTON_A, BUTTON_RIGHT};

    fn image() -> Vec<u8> {
        let mut rom = vec![0; 16 + 0x4000];
        rom[..5].copy_from_slice(b"NES\x1a\x01");
        rom[16..19].copy_from_slice(&[0x4C, 0x00, 0x80]);
        rom[16 + 0x3FFD] = 0x80;
        rom
    }

    fn console() -> Nes {
        let mut nes = Nes::from_rom(&image()).unwrap();
        nes.connect_keyboard(true);
        nes
    }

    /// A write to $4016, and the time until the next instruction's.
    fn out(nes: &mut Nes, value: u8) {
        nes.write(0x4016, value);
        for _ in 0..3 {
            nes.read(0);
        }
    }

    /// The scan the wiki describes, as Family BASIC does it. Bit n of row r is
    /// key 8r + n. The tenth row comes last.
    fn scan(nes: &mut Nes) -> [u8; 10] {
        out(nes, 5);
        std::array::from_fn(|_| {
            let mut row = 0;
            for (select, shift) in [(4, 0), (6, 4)] {
                out(nes, select);
                for _ in 0..12 {
                    nes.read(0);
                }
                let value = nes.read(0x4017);
                row |= (!value >> 1 & 0x0F) << shift;
            }
            row
        })
    }

    /// The matrix as the wiki prints it: bits 4, 3, 2, 1 of column 0, then of
    /// column 1.
    const WIKI: [[&str; 8]; 9] = [
        ["]", "[", "RETURN", "F8", "STOP", "YEN", "RSHIFT", "KANA"],
        [";", ":", "@", "F7", "^", "-", "/", "_"],
        ["K", "L", "O", "F6", "0", "P", ",", "."],
        ["J", "U", "I", "F5", "8", "9", "N", "M"],
        ["H", "G", "Y", "F4", "6", "7", "V", "B"],
        ["D", "R", "T", "F3", "4", "5", "C", "F"],
        ["A", "S", "W", "F2", "3", "E", "Z", "X"],
        ["CTR", "Q", "ESC", "F1", "2", "1", "GRPH", "LSHIFT"],
        ["LEFT", "RIGHT", "UP", "CLR HOME", "INS", "DEL", "SPACE", "DOWN"],
    ];

    #[test]
    fn every_key_is_read_where_the_wiki_has_it() {
        let mut nes = console();
        assert_eq!(scan(&mut nes), [0; 10]);
        for (row, names) in WIKI.iter().enumerate() {
            for (i, name) in names.iter().enumerate() {
                let key = key_number(name).unwrap_or_else(|| panic!("{name}"));
                nes.set_key(key, true);
                let mut expected = [0; 10];
                expected[row] = 1 << (if i < 4 { 3 - i } else { 11 - i });
                assert_eq!(scan(&mut nes), expected, "{name}");
                nes.set_key(key, false);
            }
        }
        assert_eq!(scan(&mut nes), [0; 10]);
    }

    #[test]
    fn keys_are_read_together_and_next_to_the_second_controller() {
        let mut nes = console();
        for name in ["LSHIFT", "A", "S", "2", "SPACE"] {
            nes.set_key(key_number(name).unwrap(), true);
        }
        assert_eq!(scan(&mut nes), [0, 0, 0, 0, 0, 0, 0x0C, 0x90, 0x20, 0]);
        nes.set_buttons(1, BUTTON_A | BUTTON_RIGHT);
        out(&mut nes, 1);
        out(&mut nes, 0);
        let pad = (0..8).fold(0, |pad, bit| {
            nes.read(0);
            pad | (nes.read(0x4017) & 1) << bit
        });
        assert_eq!(pad, BUTTON_A | BUTTON_RIGHT);
        nes.release_keys();
        assert_eq!(scan(&mut nes), [0; 10]);
    }

    /// Lode Runner's check, as described on the wiki, and the wrap after it.
    #[test]
    fn the_tenth_row_is_empty_and_a_disabled_matrix_reads_0() {
        let mut nes = console();
        for key in 0..72 {
            nes.set_key(key, true);
        }
        nes.set_key(72, true);
        nes.set_key(255, true);
        out(&mut nes, 5);
        for _ in 0..9 {
            out(&mut nes, 6);
            out(&mut nes, 4);
        }
        nes.read(0);
        assert_eq!(nes.read(0x4017) & 0x1E, 0x1E);
        out(&mut nes, 0);
        assert_eq!(nes.read(0x4017) & 0x1E, 0);
        out(&mut nes, 6);
        out(&mut nes, 4);
        assert_eq!(nes.read(0x4017) & 0x1E, 0, "row 0 again, with all its keys");
    }

    #[test]
    fn without_a_keyboard_nothing_changes() {
        let mut nes = Nes::from_rom(&image()).unwrap();
        assert!(!nes.keyboard_connected());
        nes.set_key(3, true);
        nes.release_keys();
        assert_eq!(scan(&mut nes), [0xFF; 10]); // the lines stay low, as in the wiki's detection
        nes.connect_keyboard(true);
        assert!(nes.keyboard_connected());
        assert_eq!(nes.device(1), InputDevice::Joypad, "the controller is still there");
        nes.connect_keyboard(true);
        nes.set_key(3, true);
        nes.connect_keyboard(true);
        assert_eq!(scan(&mut nes)[0], 0x08, "connecting twice drops no key");
        nes.connect_keyboard(false);
        assert!(!nes.keyboard_connected());
        nes.set_device(1, InputDevice::Zapper);
        nes.connect_keyboard(false);
        assert_eq!(nes.device(1), InputDevice::Zapper);
    }

    #[test]
    fn a_state_has_the_scan_and_the_host_has_the_keys() {
        let mut nes = console();
        out(&mut nes, 5);
        for _ in 0..6 {
            out(&mut nes, 6);
            out(&mut nes, 4);
        }
        nes.run_cycles(1);
        nes.set_key(key_number("W").unwrap(), true); // row 6
        let state = nes.save_state();
        let mut other = console();
        other.set_key(key_number("A").unwrap(), true); // row 6 as well
        other.load_state(&state).unwrap();
        other.read(0);
        assert_eq!(other.read(0x4017) & 0x1E, 0x0E, "row 6 with the key held now");
        // Saved before the keyboard existed: it stays plugged in.
        let old = Nes::from_rom(&image()).unwrap().save_state();
        other.load_state(&old).unwrap();
        assert!(other.keyboard_connected());
        // A console without one gets it with the state.
        let mut plain = Nes::from_rom(&image()).unwrap();
        plain.load_state(&state).unwrap();
        assert!(plain.keyboard_connected());
    }

    #[test]
    fn games_that_need_it_get_it() {
        let mut rom = image();
        rom[7] = 0x08;
        rom[15] = 0x23;
        assert!(Nes::from_rom(&rom).unwrap().keyboard_connected());
        assert!(crate::load_game(&rom, "a.nes", None).unwrap().keyboard_connected());
        rom[15] = 0x01;
        assert!(!Nes::from_rom(&rom).unwrap().keyboard_connected());
    }

    #[test]
    fn every_famicom_key_has_a_pc_key() {
        for (number, name) in KEY_NAMES.iter().enumerate() {
            assert_eq!(key_number(name), Some(number as u8), "{name} is there once");
            assert!(PC_KEYS.iter().any(|key| key.name == *name), "{name}");
        }
        for (i, key) in PC_KEYS.iter().enumerate() {
            assert_eq!(key_for_usage(key.usage), key_number(key.name), "{}", key.code);
            assert_eq!(key_for_code(key.code), key_number(key.name), "{}", key.code);
            assert!(PC_KEYS[..i].iter().all(|other| other.usage != key.usage), "{}", key.code);
        }
        assert_eq!((key_for_code("Tab"), key_for_usage(43)), (None, None));
    }

    #[test]
    fn characters_find_their_keys() {
        let named = |name, shift| Some((key_number(name).unwrap(), shift));
        for (character, expected) in [
            ('a', named("A", false)),
            ('Z', named("Z", false)),
            ('7', named("7", false)),
            ('"', named("2", true)),
            ('+', named(";", true)),
            ('=', named("-", true)),
            (';', named(";", false)),
            ('\n', named("RETURN", false)),
            (' ', named("SPACE", false)),
            ('\u{A5}', named("YEN", false)),
            ('~', None),
            ('é', None),
        ] {
            assert_eq!(key_for_char(character), expected, "{character:?}");
        }
    }
}
