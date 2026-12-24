//! The Vs. UniSystem around the console: two sticks, a coin slot, a service
//! button and eight DIP switches, all read through `$4016` and `$4017`.
//! Reference: NESdev wiki, "Vs. System".
//!
//! At home there are two ordinary controllers and no slot. So Select drops a
//! coin, and Start is the cabinet's button for a game with one player (first
//! controller) or two (second controller). The first controller always moves
//! the first player, whichever side of the cabinet that is.

use nes_cart::{VsPpu, VsProtection, VsSystem};

use crate::controller::{Peripheral, BUTTON_SELECT, BUTTON_START};
use crate::ppu::Model;
use crate::Nes;

/// How two controllers stand for the controls of the cabinet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VsControls {
    /// Select is a coin, Start the button for one player (controller 1) or
    /// two (controller 2).
    #[default]
    Home,
    /// As they are wired: controller 1 is `$4016` with the buttons 1 (Select)
    /// and 3 (Start), controller 2 is `$4017` with 2 and 4. Coins only come
    /// from `insert_coin`.
    Cabinet,
}

/// Frames that a coin holds the switch in the slot (it takes 40 to 70 ms),
/// and that pass before the next one can.
const COIN_FRAMES: u64 = 3;
const COIN_GAP: u64 = 3;

/// The switch in the coin slot.
#[derive(serde::Serialize, serde::Deserialize, Clone, Default)]
struct CoinSlot {
    /// Coins that have not passed the switch yet.
    coins: u8,
    /// The frame in which the first of them reached it.
    since: u64,
}

impl CoinSlot {
    fn insert(&mut self, frame: u64) {
        if !self.closed(frame) && self.coins == 0 {
            self.since = frame;
        }
        self.coins = self.coins.saturating_add(1).min(9);
    }

    /// Whether a coin is pressing the switch in this frame.
    fn closed(&mut self, frame: u64) -> bool {
        while self.coins > 0 {
            let passed = frame.wrapping_sub(self.since);
            if passed < COIN_FRAMES {
                return true;
            }
            if passed < COIN_FRAMES + COIN_GAP {
                return false;
            }
            self.coins -= 1;
            self.since = self.since.wrapping_add(COIN_FRAMES + COIN_GAP);
        }
        false
    }
}

/// What the cabinet puts on one of the ports besides the stick.
#[derive(serde::Serialize, serde::Deserialize, Clone, Default)]
pub(crate) struct VsPort {
    /// The DIP switches, where this port shows them.
    switches: u8,
    service: bool,
    slot: CoinSlot,
    /// The controller of the player with this number, as the host set it.
    pad: u8,
}

impl VsPort {
    /// All lines but the stick's.
    pub(crate) fn lines(&mut self, frame: u64) -> u8 {
        self.switches | u8::from(self.service) << 2 | u8::from(self.slot.closed(frame)) << 5
    }
}

/// The cabinet as the game's file describes it, and the host's settings.
pub(crate) struct Cabinet {
    system: VsSystem,
    controls: VsControls,
}

impl Cabinet {
    /// The buttons read at `$4016` and `$4017`.
    fn sticks(&self, pads: [u8; 2]) -> [u8; 2] {
        let mut sticks = match self.controls {
            VsControls::Cabinet => pads,
            VsControls::Home => {
                let [first, second] = pads.map(|pad| pad & !(BUTTON_SELECT | BUTTON_START));
                let [one, two] = pads.map(|pad| if pad & BUTTON_START != 0 { BUTTON_SELECT } else { 0 });
                if self.system.first_player_left {
                    [second | one, first | two]
                } else {
                    [first | one, second | two]
                }
            }
        };
        if self.system.protection == VsProtection::IceClimber {
            sticks = sticks.map(|stick| stick | BUTTON_START);
        }
        sticks
    }
}

/// How the PPU of a cabinet differs from a home console's.
pub(crate) fn ppu_model(ppu: VsPpu) -> Model {
    let (palette, swapped, id) = match ppu {
        VsPpu::Rp2c03 => (1, false, (0, 0)),
        VsPpu::Rp2c04(n) => (1 + u16::from(n), false, (0, 0)),
        // What games compare $2002 with. That of the RC2C05-01 is unknown;
        // its only game does not look.
        VsPpu::Rc2c05(n) => (1, true, [(0, 0), (0x3F, 0x3D), (0x1F, 0x1C), (0x1F, 0x1B)][usize::from(n.clamp(1, 4)) - 1]),
    };
    Model::rgb(palette, swapped, id)
}

impl Nes {
    /// Turn a new console into the cabinet a Vs. game was made for.
    pub(crate) fn build_cabinet(&mut self, system: VsSystem) {
        self.ppu.model = ppu_model(system.ppu);
        self.ppu.label_picture();
        self.peripherals = [Peripheral::Vs(VsPort::default()), Peripheral::Vs(VsPort::default())];
        self.vs = Some(Cabinet { system, controls: VsControls::default() });
        self.wire_sticks();
    }

    /// The cabinet a Vs. System game runs in, or `None` for other games.
    pub fn vs_system(&self) -> Option<VsSystem> {
        self.vs.as_ref().map(|cabinet| cabinet.system)
    }

    fn vs_port(&mut self, port: usize) -> Option<&mut VsPort> {
        match &mut self.peripherals[port] {
            Peripheral::Vs(port) => Some(port),
            _ => None,
        }
    }

    fn wire_sticks(&mut self) {
        let pads = [0, 1].map(|port| self.vs_port(port).map_or(0, |port| port.pad));
        if let Some(cabinet) = &self.vs {
            let sticks = cabinet.sticks(pads);
            for (controller, buttons) in self.controllers.iter_mut().zip(sticks) {
                controller.buttons = buttons;
            }
        }
    }

    /// `set_buttons` on a cabinet.
    pub(crate) fn set_vs_buttons(&mut self, player: usize, buttons: u8) {
        let Some(port) = self.vs_port(player) else { return };
        let pressed = buttons & !port.pad;
        port.pad = buttons;
        let home = self.vs.as_ref().is_some_and(|cabinet| cabinet.controls == VsControls::Home);
        if home && pressed & BUTTON_SELECT != 0 {
            self.insert_coin();
        }
        self.wire_sticks();
    }

    /// Drop a coin into the slot of a Vs. cabinet (nothing on other consoles).
    pub fn insert_coin(&mut self) {
        let frame = self.ppu.frame_count;
        if let Some(port) = self.vs_port(0) {
            port.slot.insert(frame);
        }
    }

    /// Hold or release the service button inside a Vs. cabinet, which most
    /// games take for a free credit.
    pub fn set_vs_service(&mut self, pressed: bool) {
        if let Some(port) = self.vs_port(0) {
            port.service = pressed;
        }
    }

    /// The DIP switches of a Vs. cabinet: switch 1 is bit 0. All are off at
    /// first, which gives every game the PPU colours its file names.
    pub fn vs_dips(&self) -> u8 {
        match &self.peripherals {
            [Peripheral::Vs(low), Peripheral::Vs(high)] => low.switches >> 3 | high.switches,
            _ => 0,
        }
    }

    /// Set the DIP switches. Most games look at them once, after a reset.
    pub fn set_vs_dips(&mut self, dips: u8) {
        for (port, switches) in [(dips & 0x03) << 3, dips & 0xFC].into_iter().enumerate() {
            if let Some(port) = self.vs_port(port) {
                port.switches = switches;
            }
        }
    }

    /// Choose what Select and Start of the two controllers do on a cabinet.
    pub fn set_vs_controls(&mut self, controls: VsControls) {
        if let Some(cabinet) = &mut self.vs {
            cabinet.controls = controls;
        }
        self.wire_sticks();
    }

    /// Make the ports of a loaded state fit this console.
    pub(super) fn adopt_ports(&self, ports: &mut [Peripheral; 2]) -> Result<(), String> {
        let cabinets = ports.iter().filter(|port| matches!(port, Peripheral::Vs(_))).count();
        match (&self.vs, cabinets) {
            (None, 0) | (Some(_), 2) => Ok(()),
            // Saved by a version that took the game for a NES cartridge.
            (Some(_), 0) => {
                *ports = self.peripherals.clone();
                Ok(())
            }
            _ => Err("State belongs to another kind of console".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{InputDevice, BUTTON_A, BUTTON_B, BUTTON_LEFT, BUTTON_UP};

    /// A Vs. game with a NES 2.0 header that loops at $8000.
    fn image(system_type: u8, device: u8) -> Vec<u8> {
        let mut rom = vec![0; 16 + 0x8000 + 0x4000];
        rom[..8].copy_from_slice(&[b'N', b'E', b'S', 0x1A, 2, 2, 0x38, 0x69]);
        (rom[13], rom[15]) = (system_type, device);
        rom[16..19].copy_from_slice(&[0x4C, 0x00, 0x80]);
        rom[16 + 0x7FFD] = 0x80;
        rom
    }

    fn cabinet(system_type: u8, device: u8) -> Nes {
        Nes::from_rom(&image(system_type, device)).unwrap()
    }

    /// Strobe, then read a port as often as a game does.
    fn read_port(nes: &mut Nes, port: u16) -> (u8, u8) {
        nes.write(0x4016, 1);
        nes.read(0);
        nes.write(0x4016, 0);
        let (mut serial, mut lines) = (0, 0);
        for bit in 0..8 {
            nes.write(0, 0xFF); // the cabinet drives all lines, whatever the bus held
            let value = nes.read(0x4016 + port);
            serial |= (value & 1) << bit;
            lines = value & !1;
        }
        (serial, lines)
    }

    #[test]
    fn lines_and_dip_switches_are_where_the_wiki_shows_them() {
        let mut nes = cabinet(0, 4);
        assert_eq!([read_port(&mut nes, 0), read_port(&mut nes, 1)], [(0, 0), (0, 0)]);
        for switch in 0..8 {
            nes.set_vs_dips(1 << switch);
            assert_eq!(nes.vs_dips(), 1 << switch);
            let expected = [0x08, 0x10, 0x04, 0x08, 0x10, 0x20, 0x40, 0x80][switch];
            let lines = [read_port(&mut nes, 0).1, read_port(&mut nes, 1).1];
            assert_eq!(lines, if switch < 2 { [expected, 0] } else { [0, expected] }, "switch {}", switch + 1);
        }
        nes.set_vs_dips(0);
        nes.set_vs_service(true);
        assert_eq!([read_port(&mut nes, 0).1, read_port(&mut nes, 1).1], [0x04, 0]);
        nes.set_vs_service(false);
        assert_eq!(read_port(&mut nes, 0).1, 0);
    }

    #[test]
    fn the_first_controller_moves_the_first_player() {
        let moves = BUTTON_A | BUTTON_LEFT;
        for (device, first, second) in [(4, 0, 1), (5, 1, 0)] {
            let mut nes = cabinet(0, device);
            nes.set_buttons(0, moves);
            nes.set_buttons(1, BUTTON_B | BUTTON_UP);
            assert_eq!(read_port(&mut nes, first).0, moves);
            assert_eq!(read_port(&mut nes, second).0, BUTTON_B | BUTTON_UP);
            // The buttons 1 and 2 are not part of the sticks and stay.
            nes.set_buttons(1, 0);
            nes.set_buttons(0, BUTTON_START);
            assert_eq!([read_port(&mut nes, 0).0, read_port(&mut nes, 1).0], [BUTTON_SELECT, 0]);
            nes.set_buttons(0, 0);
            nes.set_buttons(1, BUTTON_START);
            assert_eq!([read_port(&mut nes, 0).0, read_port(&mut nes, 1).0], [0, BUTTON_SELECT]);
        }
    }

    #[test]
    fn cabinet_controls_are_not_rearranged() {
        let mut nes = cabinet(0, 5);
        nes.set_vs_controls(VsControls::Cabinet);
        nes.set_buttons(0, BUTTON_SELECT | BUTTON_LEFT);
        nes.set_buttons(1, BUTTON_START | BUTTON_A);
        assert_eq!(read_port(&mut nes, 0), (BUTTON_SELECT | BUTTON_LEFT, 0));
        assert_eq!(read_port(&mut nes, 1), (BUTTON_START | BUTTON_A, 0));
        nes.set_vs_controls(VsControls::Home);
        assert_eq!(read_port(&mut nes, 0).0, BUTTON_A, "held buttons follow the setting");
    }

    /// The frames in which the coin line is high, over `frames` frames.
    fn coin_frames(nes: &mut Nes, frames: u32) -> Vec<bool> {
        (0..frames)
            .map(|_| {
                let high = read_port(nes, 0).1 & 0x20 != 0;
                nes.run_frame();
                high
            })
            .collect()
    }

    #[test]
    fn select_drops_one_coin_however_long_it_is_held() {
        let mut nes = cabinet(0, 4);
        nes.run_frame();
        for port in 0..2 {
            nes.set_buttons(port, BUTTON_SELECT);
            nes.set_buttons(port, BUTTON_SELECT | BUTTON_LEFT);
            let coin = coin_frames(&mut nes, 20);
            assert_eq!(coin.iter().filter(|&&high| high).count(), 3);
            assert!(coin[..3].iter().all(|&high| high));
            assert_eq!(read_port(&mut nes, port as u16).0 & BUTTON_SELECT, 0, "not a button of the cabinet");
            nes.set_buttons(port, 0);
        }
    }

    #[test]
    fn coins_wait_for_each_other_and_none_stays_in_the_slot() {
        let mut nes = cabinet(0, 4);
        nes.run_frame();
        for _ in 0..3 {
            nes.insert_coin();
        }
        let line: String = coin_frames(&mut nes, 24).into_iter().map(|high| if high { '#' } else { '.' }).collect();
        assert_eq!(line, "###...###...###.........");
        // Nobody looked while this one passed.
        nes.insert_coin();
        for _ in 0..10 {
            nes.run_frame();
        }
        assert_eq!(read_port(&mut nes, 0).1, 0);
        nes.insert_coin();
        assert_eq!(read_port(&mut nes, 0).1, 0x20);
    }

    #[test]
    fn ice_climber_sees_buttons_3_and_4_held() {
        let mut nes = cabinet(0x40, 4);
        assert_eq!([read_port(&mut nes, 0).0, read_port(&mut nes, 1).0], [BUTTON_START; 2]);
        nes.set_buttons(0, BUTTON_A);
        assert_eq!(read_port(&mut nes, 0).0, BUTTON_START | BUTTON_A);
    }

    #[test]
    fn other_devices_cannot_replace_the_cabinets_controls() {
        let mut nes = cabinet(0, 4);
        nes.set_vs_dips(0xFF);
        nes.set_device(1, InputDevice::Zapper);
        assert_eq!((nes.device(1), nes.vs_dips()), (InputDevice::Joypad, 0xFF));
        // And a home console has none of this.
        let mut rom = image(0, 0);
        (rom[6], rom[7]) = (0, 8);
        let mut nes = Nes::from_rom(&rom).unwrap();
        nes.insert_coin();
        nes.set_vs_dips(0xFF);
        nes.set_vs_service(true);
        nes.set_buttons(0, BUTTON_SELECT);
        assert_eq!((nes.vs_system(), nes.vs_dips()), (None, 0));
        nes.write(0x4016, 1);
        nes.read(0);
        nes.write(0x4016, 0);
        nes.write(0, 0x40);
        assert_eq!(nes.read(0x4016), 0x40);
    }

    #[test]
    fn a_state_keeps_coins_and_switches_and_only_fits_a_cabinet() {
        let mut nes = cabinet(0, 4);
        nes.run_frame();
        nes.set_vs_dips(0x81);
        nes.insert_coin();
        nes.insert_coin();
        let state = nes.save_state();
        let mut other = cabinet(0, 4);
        other.load_state(&state).unwrap();
        assert_eq!((other.vs_dips(), read_port(&mut other, 0).1), (0x81, 0x28));
        assert_eq!(coin_frames(&mut other, 12), coin_frames(&mut nes, 12));

        // The same program and board without the cabinet around it.
        let mut rom = image(0, 0);
        rom[6] = 0x08;
        rom[7] = 0x08;
        let mut home = Nes::from_rom(&rom).unwrap();
        rom[7] = 0x09;
        let mut arcade = Nes::from_rom(&rom).unwrap();
        arcade.set_vs_dips(0x05);
        let before = home.save_state();
        assert!(home.load_state(&arcade.save_state()).unwrap_err().contains("another kind of console"));
        assert!(home.save_state() == before);
        // A version without Vs. support saved such a game as a home console.
        home.run_frame();
        arcade.load_state(&home.save_state()).unwrap();
        assert_eq!((arcade.vs_dips(), arcade.cpu_state()), (0x05, home.cpu_state()));
        assert!(arcade.frame_buffer().iter().all(|pixel| pixel >> 9 == 1), "the RP2C03's colours");
    }

    /// The 2C02 leaves out a dot of every other frame for its color carrier.
    #[test]
    fn an_rgb_ppu_draws_frames_of_equal_length() {
        let mut home = image(0, 0);
        (home[6], home[7]) = (0, 8);
        for (rom, lengths) in [(image(0, 4), [89342, 89342]), (home, [89341, 89342])] {
            let mut nes = Nes::from_rom(&rom).unwrap();
            nes.write(0x2001, 0x18);
            nes.run_frame();
            nes.run_frame();
            let mut seen = [0, 1].map(|_| {
                let dots = |nes: &Nes| {
                    let beam = i64::from(nes.ppu.scanline * 341 + nes.ppu.dot);
                    nes.ppu.master_clock / 4 - beam
                };
                let before = dots(&nes);
                nes.run_frame();
                dots(&nes) - before
            });
            seen.sort();
            assert_eq!(seen, lengths);
        }
    }

    #[test]
    fn a_2c05_swaps_two_registers_and_names_itself() {
        for (system_type, mask, id) in [(8, 0x1F, 0), (9, 0x3F, 0x3D), (10, 0x1F, 0x1C), (11, 0x1F, 0x1B), (0, 0x1F, 0)] {
            let mut nes = cabinet(system_type, 4);
            let swapped = system_type >= 8;
            nes.write(0x2000, 0x1E);
            nes.write(0x2009, 0x84);
            let expected = if swapped { (0x84, 0x1E) } else { (0x1E, 0x84) };
            let (ctrl, mask_register, ..) = nes.ppu.debug_regs();
            assert_eq!((ctrl, mask_register), expected, "type {system_type}");
            nes.write(0x2003, 0); // leaves 0 as the PPU's open bus
            assert_eq!(nes.read(0x2002) & mask, id, "type {system_type}");
            assert_eq!(nes.peek(0x2002) & mask, id, "type {system_type}");
        }
    }
}
