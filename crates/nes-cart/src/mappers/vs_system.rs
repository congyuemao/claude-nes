//! Boards that only exist in the Vs. System cabinet: the main board without a
//! daughterboard (mapper 99), and Namco's 108 with a protection chip next to
//! it (mapper 206 with a Vs. protection). Games on an MMC1, UxROM, Sunsoft-3,
//! VRC1 or plain 108 use the ordinary boards.
//! References: NESdev wiki, "INES Mapper 099", "INES Mapper 206" and
//! "Vs. System"; the protection chips' data is from MAME's `vsnes.cpp`.

use crate::{CartBase, ConsoleType, Hooks, Mapper, PpuSync, RomInfo, VsProtection};

/// Mapper 99: six sockets for 8 KiB chips, and 2 KiB of RAM at $6000. The
/// third bit written to $4016 selects between the two CHR sockets (and, on
/// Gumshoe's rewired board, between two chips at $8000).
#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct MainBoard {
    base: CartBase,
    upper: bool,
}

impl MainBoard {
    pub(super) fn new(info: &RomInfo) -> Self {
        let mut base = CartBase::new(info);
        // iNES 1.0 cannot say 2 KiB.
        if !info.nes2 || base.prg_ram.is_empty() {
            base.prg_ram.resize(0x800, 0);
            base.battery_offset = 0;
            base.battery_len = if info.battery { 0x800 } else { 0 };
        }
        let mut board = Self { base, upper: false };
        board.select(false);
        board
    }

    /// The socket of the first PRG chip: a program of less than 32 KiB ends
    /// at $FFFF.
    fn first_socket(&self) -> usize {
        4usize.saturating_sub(self.base.prg_banks_8k())
    }

    fn select(&mut self, upper: bool) {
        self.upper = upper;
        let first = self.first_socket();
        for slot in first..4 {
            self.base.set_prg_8k(slot, (slot - first) as isize);
        }
        if upper && self.base.prg_banks_8k() > 4 {
            self.base.set_prg_8k(0, 4);
        }
        self.base.set_chr_8k(upper.into());
    }

    fn read_cpu(&self, addr: u16, open_bus: u8) -> u8 {
        if addr >= 0x8000 && usize::from(addr >> 13 & 3) < self.first_socket() {
            return open_bus; // an empty socket
        }
        self.base.cpu_read(addr, open_bus)
    }
}

impl Mapper for MainBoard {
    crate::mapper::impl_mapper_state!();

    fn base(&self) -> &CartBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut CartBase {
        &mut self.base
    }
    fn hooks(&self) -> Hooks {
        // CHR switches with a write to $4016, which the console does not
        // treat as one to the board: the PPU has to be up to date anyway.
        Hooks { ppu: PpuSync::Strict, ..Hooks::NONE }
    }
    fn name(&self) -> &'static str {
        "Vs. System main board"
    }
    fn cpu_read(&mut self, addr: u16, open_bus: u8) -> u8 {
        self.read_cpu(addr, open_bus)
    }
    fn cpu_peek(&self, addr: u16) -> u8 {
        self.read_cpu(addr, 0)
    }
    fn snoop_cpu_write(&mut self, addr: u16, value: u8) {
        if addr == 0x4016 {
            self.select(value & 4 != 0);
        }
    }
    fn ppu_read(&mut self, addr: u16) -> u8 {
        self.ppu_peek(addr)
    }
    fn ppu_peek(&self, addr: u16) -> u8 {
        if addr < 0x2000 && self.upper && self.base.chr_banks_1k() <= 8 {
            // The second socket is empty. The PPU's data lines are its low
            // address lines, and keep that value.
            return addr as u8;
        }
        self.base.ppu_read(addr)
    }
    fn reset(&mut self, _soft: bool) {
        self.select(false);
    }
}

/// What a protection chip answers.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, PartialEq, Eq)]
enum Chip {
    /// Marked "127", R.B.I. Baseball.
    N127,
    /// Marked "128", T.K.O. Boxing.
    N128,
    SuperXevious,
}

const N127: [u8; 32] = [
    0xFF, 0xFD, 0xF5, 0xF4, 0xB4, 0xB4, 0xA6, 0x2E, 0x2F, 0x6F, 0x6F, 0x7D, 0xD5, 0xD4, 0x94, 0x94, //
    0x86, 0x2E, 0x2F, 0x6F, 0x6B, 0x79, 0xD1, 0xD0, 0x92, 0x92, 0x8D, 0x65, 0x64, 0x34, 0xB0, 0xA2,
];
const N128: [u8; 32] = [
    0xFF, 0xBF, 0xB7, 0x97, 0x97, 0x17, 0x57, 0x4F, 0x6F, 0x6B, 0xEB, 0xA9, 0xB1, 0x90, 0x94, 0x14, //
    0x56, 0x4E, 0x6F, 0x6B, 0xEB, 0xA9, 0xB1, 0x90, 0xD4, 0x5C, 0x3E, 0x26, 0x87, 0x83, 0x13, 0x00,
];

impl Chip {
    /// The answer at `addr`, if the chip has one, and its next position.
    fn read(self, addr: u16, position: u8, open_bus: u8) -> Option<(u8, u8)> {
        // A read of the even address starts the sequence, each read of the
        // odd one takes a step.
        let sequence = |data: &[u8; 32]| {
            if addr & 1 == 0 {
                (open_bus, 0)
            } else {
                (data[usize::from(position & 31)], (position + 1) & 31)
            }
        };
        match (self, addr) {
            (Chip::N127, 0x5600 | 0x5601 | 0x5E00 | 0x5E01) => Some(sequence(&N127)),
            (Chip::N128, 0x5E00 | 0x5E01) => Some(sequence(&N128)),
            // Two sets of answers, changed by the first question.
            (Chip::SuperXevious, 0x54FF) => Some((0x05, position ^ 1)),
            (Chip::SuperXevious, 0x5678) => Some((position & 1, position)),
            (Chip::SuperXevious, 0x578F) => Some((if position & 1 != 0 { 0x89 } else { 0xD1 }, position)),
            (Chip::SuperXevious, 0x5567) => Some((if position & 1 != 0 { 0x37 } else { 0x3E }, position)),
            _ => None,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Protected108 {
    base: CartBase,
    select: u8,
    regs: [u8; 8],
    chip: Chip,
    position: u8,
}

impl Protected108 {
    /// `None` unless the game asks a chip.
    pub(super) fn new(info: &RomInfo) -> Option<Self> {
        let ConsoleType::VsSystem(vs) = info.console_type else { return None };
        let chip = match vs.protection {
            VsProtection::RbiBaseball => Chip::N127,
            VsProtection::TkoBoxing => Chip::N128,
            VsProtection::SuperXevious => Chip::SuperXevious,
            VsProtection::None | VsProtection::IceClimber => return None,
        };
        let mut base = CartBase::new(info);
        base.prg_ram_enabled = !info.nes2 || info.total_prg_ram() != 0;
        let mut board = Self { base, select: 0, regs: [0, 2, 4, 5, 6, 7, 0, 1], chip, position: 0 };
        board.sync();
        Some(board)
    }

    fn sync(&mut self) {
        let [left, right, tiles @ .., a, b] = self.regs;
        for (slot, bank) in [a.into(), b.into(), -2, -1].into_iter().enumerate() {
            self.base.set_prg_8k(slot, bank);
        }
        self.base.set_chr_2k(0, (left >> 1).into());
        self.base.set_chr_2k(1, (right >> 1).into());
        for (i, bank) in tiles.into_iter().enumerate() {
            self.base.set_chr_1k(4 + i, bank.into());
        }
    }

    fn keep_board(&mut self, live: &mut Self) -> Result<(), String> {
        if self.chip == live.chip {
            Ok(())
        } else {
            Err("Protection chip differs".into())
        }
    }
}

impl Mapper for Protected108 {
    crate::mapper::impl_mapper_state!(keep_board);

    fn base(&self) -> &CartBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut CartBase {
        &mut self.base
    }
    fn hooks(&self) -> Hooks {
        Hooks::NONE
    }
    fn name(&self) -> &'static str {
        "Namco 108 (Vs. System, protected)"
    }
    fn cpu_read(&mut self, addr: u16, open_bus: u8) -> u8 {
        if let Some((value, position)) = self.chip.read(addr, self.position, open_bus) {
            self.position = position;
            return value;
        }
        self.base.cpu_read(addr, open_bus)
    }
    fn cpu_peek(&self, addr: u16) -> u8 {
        self.chip.read(addr, self.position, 0).map_or_else(|| self.base.cpu_read(addr, 0), |(value, _)| value)
    }
    fn cpu_write(&mut self, addr: u16, value: u8) {
        match addr {
            0x6000..=0x7FFF => self.base.write_prg_ram(addr, value),
            0x8000..=0x9FFF if addr & 1 == 0 => self.select = value & 7,
            0x8000..=0x9FFF => {
                let mask = if self.select < 6 { 0x3F } else { 0x0F };
                self.regs[usize::from(self.select & 7)] = value & mask;
                self.sync();
            }
            _ => {}
        }
    }
    fn reset(&mut self, _soft: bool) {
        self.position = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::info;
    use super::*;
    use crate::{Mirroring, VsSystem};

    fn protected(protection: VsProtection) -> Protected108 {
        let mut i = info(206, 0, 8, 8);
        i.console_type = ConsoleType::VsSystem(VsSystem { protection, ..VsSystem::PLAIN });
        Protected108::new(&i).unwrap()
    }

    #[test]
    fn the_third_bit_of_4016_selects_the_chr_socket() {
        let mut m = MainBoard::new(&info(99, 0, 2, 2));
        assert_eq!(m.base.mirroring, Mirroring::FourScreen);
        assert_eq!([m.ppu_read(0), m.ppu_read(0x1C00)], [0, 7]);
        m.snoop_cpu_write(0x4016, 0xFB);
        m.snoop_cpu_write(0x4017, 4);
        m.cpu_write(0x8000, 4);
        assert_eq!(m.ppu_read(0), 0);
        m.snoop_cpu_write(0x4016, 4);
        assert_eq!([m.ppu_read(0), m.ppu_read(0x1C00)], [8, 15]);
        assert_eq!([0x8000, 0xA000, 0xC000, 0xE000].map(|a| m.cpu_read(a, 0xAD)), [0, 1, 2, 3]);
        m.reset(true);
        assert_eq!(m.ppu_read(0), 0);
    }

    #[test]
    fn empty_sockets_are_open_bus() {
        let mut i = info(99, 0, 2, 1);
        i.prg_rom.drain(..0x2000); // 24 KiB: $A000-$FFFF
        let mut m = MainBoard::new(&i);
        assert_eq!([0x8000, 0xA000, 0xC000, 0xE000].map(|a| m.cpu_read(a, 0xAD)), [0xAD, 1, 2, 3]);
        m.snoop_cpu_write(0x4016, 4);
        assert_eq!([m.ppu_read(0x0412), m.ppu_read(0x1F34)], [0x12, 0x34]);
        m.ppu_write(0x2C00, 7);
        assert_eq!(m.ppu_read(0x2C00), 7);
    }

    #[test]
    fn gumshoe_switches_a_program_bank_with_the_tiles() {
        for prg_banks in [5, 6] {
            let mut i = info(99, 0, 3, 2);
            i.prg_rom.truncate(prg_banks * 0x2000);
            let mut m = MainBoard::new(&i);
            assert_eq!([0x8000, 0xE000].map(|a| m.cpu_read(a, 0)), [0, 3]);
            m.snoop_cpu_write(0x4016, 4);
            assert_eq!([0x8000, 0xA000, 0xE000].map(|a| m.cpu_read(a, 0)), [4, 1, 3]);
        }
    }

    #[test]
    fn the_main_board_has_2_kib_of_ram() {
        let mut i = info(99, 0, 2, 2);
        i.nes2 = false;
        i.prg_ram_size = 0x2000;
        for mut m in [MainBoard::new(&i), MainBoard::new(&info(99, 0, 2, 2))] {
            m.cpu_write(0x6123, 0x5A);
            assert_eq!([0x6123, 0x6923, 0x7923].map(|a| m.cpu_read(a, 0)), [0x5A; 3]);
            assert!(m.battery_ram().is_none());
        }
        (i.battery, i.prg_ram_size, i.prg_nvram_size) = (true, 0, 0x2000);
        assert_eq!(MainBoard::new(&i).battery_ram().unwrap().len(), 0x800);
    }

    #[test]
    fn protected_108_banks_like_a_namco_108() {
        let mut m = protected(VsProtection::TkoBoxing);
        let mut plain = super::super::create(&info(206, 0, 8, 8)).unwrap();
        let mut value = 0x35u8;
        for step in 0..200u16 {
            value = value.wrapping_mul(29).wrapping_add(17);
            let addr = 0x8000 | (step * 0x137);
            m.cpu_write(addr, value);
            plain.cpu_write(addr, value);
            for a in [0x8000, 0xA000, 0xC000, 0xE000] {
                assert_eq!(m.cpu_read(a, 0), plain.cpu_read(a, 0), "step {step}");
            }
            for page in 0..8 {
                assert_eq!(m.ppu_read(page * 0x400), plain.ppu_read(page * 0x400), "step {step}");
            }
        }
    }

    #[test]
    fn the_127_and_128_chips_answer_from_a_list() {
        for (protection, data, addresses) in [
            (VsProtection::TkoBoxing, N128, &[0x5E00][..]),
            (VsProtection::RbiBaseball, N127, &[0x5E00, 0x5600]),
        ] {
            let mut m = protected(protection);
            for &addr in addresses {
                m.cpu_read(addr + 1, 0);
                assert_eq!(m.cpu_read(addr, 0x5E), 0x5E);
                for round in 0..2 {
                    for expected in data {
                        assert_eq!(m.cpu_peek(addr + 1), expected, "looking changes nothing");
                        assert_eq!(m.cpu_read(addr + 1, 0), expected, "round {round}");
                    }
                }
                m.cpu_read(addr + 1, 0);
                m.cpu_read(addr, 0);
                assert_eq!(m.cpu_read(addr + 1, 0), 0xFF);
            }
            let saved = m.save_state();
            assert_eq!(m.cpu_read(0x5E01, 0), data[1]);
            m.load_state(&saved).unwrap();
            assert_eq!(m.cpu_read(0x5E01, 0), data[1]);
        }
        assert_eq!(protected(VsProtection::TkoBoxing).cpu_read(0x5601, 0xAD), 0xAD);
    }

    #[test]
    fn super_xevious_gets_two_sets_of_answers() {
        let mut m = protected(VsProtection::SuperXevious);
        let mut ask = || [0x54FF, 0x5678, 0x578F, 0x5567].map(|a| m.cpu_read(a, 0));
        assert_eq!(ask(), [0x05, 0x01, 0x89, 0x37]);
        assert_eq!(ask(), [0x05, 0x00, 0xD1, 0x3E]);
        assert_eq!(ask(), [0x05, 0x01, 0x89, 0x37]);
    }

    #[test]
    fn a_state_of_another_chip_is_refused() {
        let mut m = protected(VsProtection::TkoBoxing);
        crate::mapper::rejects(&mut m, |s| s.chip = Chip::N127);
    }
}
