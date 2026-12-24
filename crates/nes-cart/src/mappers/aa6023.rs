//! NES 2.0 mapper 268: the AA6023 ASIC (sold as SMD132 and SMD133) of the
//! COOLBOY and MINDKIDS multicarts and of modern re-releases. An MMC3 clone
//! whose bank registers are eight bits wide, with six more registers that
//! replace upper address lines by fixed values or turn the MMC3 into an NROM.
//! Reference: NESdev wiki, "NES 2.0 Mapper 268"; the letters for the register
//! bits are the wiki's.
//!
//! Banks are numbers of address lines here: bit 0 of an 8 KiB PRG bank is PRG
//! A13, bit 0 of a 1 KiB CHR bank is CHR A10.

use super::mmc3::ScanlineIrq;
use super::{hv_mirroring, single_screen};
use crate::{CartBase, Mapper, Mirroring, PpuSync, RomInfo};

/// How the six registers are wired: submapper bits 1-3. Bit 0 only says where
/// the registers are.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
enum Wiring {
    /// 0/1: COOLBOY, MINDKIDS and others, up to 32 MiB (64 MiB on YH2018A).
    Original,
    /// 2/3: die AA6023B, with another order of the bits in `$xxx1`.
    Revised,
    /// 4/5: KP-6022, LD622D. PRG A20-A21 come from `$xxx0`.
    Small,
    /// 6/7: J-852C, two PRG ROM chips selected by CHR A17.
    TwoChips,
    /// 8/9: SMD72A_V5S_V01, 2 MiB, and CHR RAM that can be write-protected.
    ProtectedChr,
    /// 10/11: SMD172C-L1, with one-screen mirroring.
    OneScreen,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Aa6023 {
    base: CartBase,
    wiring: Wiring,
    /// The page of the CPU's address space the registers answer in.
    register_page: u16,
    /// MMC3 `$8000`: register number, PRG and CHR layout.
    select: u8,
    regs: [u8; 8],
    /// MMC3 `$A000`, or how the header sets it before the first write.
    horizontal: bool,
    /// `$xxx0` to `$xxx5`.
    outer: [u8; 6],
    irq: ScanlineIrq,
    /// What the MMC3 part puts on CHR A10-A17 for each 1 KiB slot.
    chr_pages: [u8; 8],
    /// Boards with CHR ROM can have CHR RAM as well (`$xxx4`).
    chr_ram: Vec<u8>,
    /// PPU A10-A12, which decide what CHR A17 is right now (`TwoChips`).
    ppu_page: u8,
}

// $xxx0
const CHR_A17_FIXED: u8 = 0x80; // A
const PRG_A17_FIXED: u8 = 0x40; // B
const D: u8 = 0x08;
const ORDINARY_MIRRORING: u8 = 0x20; // S, OneScreen
const CHR_PROTECT: u8 = 0x10; // ProtectedChr
// $xxx1
const PRG_A18_FIXED: u8 = 0x80; // G
const PRG_A19_MMC3: u8 = 0x40; // H
const PRG_A20_MMC3: u8 = 0x20; // I
const SC0: u8 = 0x01;
// $xxx3
const LOCK: u8 = 0x80; // N
const WEIRD: u8 = 0x40;
const RAM_AT_5000: u8 = 0x20; // Z
const GNROM: u8 = 0x10;
const SC1: u8 = 0x01;
// $xxx4
const MIXED_CHR: u8 = 0x01; // V
// $xxx5
const MEGA_UNROM: u8 = 0x10; // W

/// PRG A25 of the 64 MiB board, as an 8 KiB bank number.
const A25: usize = 1 << 12;

impl Aa6023 {
    const POWER_ON_BANKS: [u8; 8] = [0, 2, 4, 5, 6, 7, 0, 1];

    /// `None` for the submappers nobody has described yet.
    pub(super) fn new(info: &RomInfo) -> Option<Self> {
        // iNES mapper 224 (Jncota KT-008) is the same chip wired as submapper 1.
        let submapper = if info.mapper == 224 { 1 } else { info.submapper };
        let wiring = match submapper >> 1 {
            0 => Wiring::Original,
            1 => Wiring::Revised,
            2 => Wiring::Small,
            3 => Wiring::TwoChips,
            4 => Wiring::ProtectedChr,
            5 => Wiring::OneScreen,
            _ => return None,
        };
        let register_page = match submapper {
            sub if sub & 1 != 0 => 5,
            2 => 7,
            _ => 6,
        };
        let mut base = CartBase::new(info);
        if base.chr_is_ram && !info.nes2 {
            // iNES 1.0 cannot say how much there is: as much as the chip addresses.
            base.chr.resize(256 << 10, 0);
        }
        let chr_ram = if base.chr_is_ram { Vec::new() } else { vec![0; info.total_chr_ram()] };
        let mut cart = Self {
            horizontal: base.header_mirroring == Mirroring::Horizontal,
            base,
            wiring,
            register_page,
            select: 0,
            regs: Self::POWER_ON_BANKS,
            outer: [0; 6],
            irq: ScanlineIrq::default(),
            chr_pages: [0; 8],
            chr_ram,
            ppu_page: 0,
        };
        cart.restart();
        Some(cart)
    }

    /// Reset clears the ASIC: multicarts then show their menu again.
    fn restart(&mut self) {
        self.select = 0;
        self.regs = Self::POWER_ON_BANKS;
        self.outer = [0; 6];
        // The counter forgets, but the PPU's address line is what it is.
        let a12 = std::mem::take(&mut self.irq.a12);
        self.irq = ScanlineIrq::default();
        self.irq.a12 = a12;
        self.horizontal = self.base.header_mirroring == Mirroring::Horizontal;
        self.base.prg_ram_enabled = false;
        self.sync();
    }

    fn sync(&mut self) {
        self.sync_chr();
        self.sync_prg();
        self.sync_mirroring();
    }

    /// The MMC3's CHR A16 and A17 (bits 6 and 7) as they leave the ASIC at
    /// this moment.
    fn chr_lines(&self) -> u8 {
        self.chr_pages[usize::from(self.ppu_page & 7)]
    }

    /// What the MMC3 part selects at each 8 KiB slot.
    fn mmc3_prg_banks(&self) -> [u8; 4] {
        let [.., a, b] = self.regs;
        let mut banks = if self.select & 0x40 != 0 {
            [0xFE, b, a, 0xFF]
        } else if self.outer[3] & WEIRD != 0 {
            // "Weird" mode: bank 0 in place of the last two.
            [a, b, 0, 0]
        } else {
            [a, b, 0xFE, 0xFF]
        };
        if self.outer[5] & MEGA_UNROM != 0 {
            // CHR A16 and A17 replace PRG A18 and A19, in the fixed banks as
            // well. They depend on what the PPU is reading, so games set all
            // CHR registers alike there; then the first speaks for all.
            let lines = self.chr_lines() >> 1 & 0x60;
            banks = banks.map(|bank| bank & !0x60 | lines);
        }
        banks
    }

    fn sync_prg(&mut self) {
        let [r0, r1, _, r3, ..] = self.outer.map(usize::from);
        // The address lines the registers offer.
        let (whole_32k, upper) = match self.wiring {
            Wiring::Original | Wiring::TwoChips => {
                (r1 & 0x02 != 0, (r1 & 0x10) << 3 | (r1 & 0x0C) << 6 | (r0 & 0x30) << 6)
            }
            Wiring::Revised => {
                (r1 & 0x10 == 0, (r1 & 0x08) << 4 | (r1 & 0x04) << 6 | (r1 & 0x02) << 8 | (r0 & 0x30) << 6)
            }
            Wiring::Small => (r1 & 0x02 != 0, (r0 & 0x30) << 3),
            // The wiki shows no bit for A20 here, though it gives the board
            // 2 MiB. The Empire Strikes Back (submapper 8) sets the usual one
            // to fetch its pictures from the second half; FCEUmm agrees.
            Wiring::ProtectedChr => (r1 & 0x02 != 0, (r1 & 0x10) << 3),
            Wiring::OneScreen => (r1 & 0x02 != 0, (r1 & 0x10) << 3 | (r1 & 0x0C) << 6),
        };
        let offset = upper | (r0 & 0x07) << 4 | r3 & 0x0E;
        // The lines that come from the CPU and from the MMC3 instead.
        let (from_cpu, mut from_mmc3) = match (self.outer[3] & GNROM != 0, whole_32k) {
            (false, _) => (0, 0x0F),
            (true, false) => (0x01, 0),
            (true, true) => (0x03, 0),
        };
        for (mmc3, line) in [
            (self.outer[0] & PRG_A17_FIXED == 0, 0x10),
            (self.outer[1] & PRG_A18_FIXED == 0, 0x20),
            (self.outer[1] & PRG_A19_MMC3 != 0, 0x40),
            (self.outer[1] & PRG_A20_MMC3 != 0, 0x80),
        ] {
            if mmc3 {
                from_mmc3 |= line;
            }
        }
        let banks = self.mmc3_prg_banks();
        for (slot, mmc3) in banks.into_iter().enumerate() {
            let mut bank = offset & !(from_cpu | from_mmc3) | slot & from_cpu | usize::from(mmc3) & from_mmc3;
            if self.wiring == Wiring::TwoChips {
                let chip = self.base.prg_banks_8k() / 2;
                let second = if self.outer[0] & CHR_A17_FIXED != 0 {
                    self.outer[0] & D != 0
                } else {
                    self.chr_lines() & 0x80 != 0
                };
                bank = bank % chip.max(1) + if second { chip } else { 0 };
            } else if self.has_64_mib() && self.outer[1] & SC0 == 0 && self.outer[3] & SC1 != 0 {
                bank |= A25;
            }
            self.base.set_prg_8k(slot, bank as isize);
        }
    }

    fn has_64_mib(&self) -> bool {
        self.wiring == Wiring::Original && self.base.prg_banks_8k() > A25
    }

    /// With SC0 and SC1 both clear, CPU A0 drives PRG A25 of a 64 MiB board:
    /// odd addresses read the second half of the ROM.
    fn alternates_halves(&self) -> bool {
        self.has_64_mib() && self.outer[1] & SC0 == 0 && self.outer[3] & SC1 == 0
    }

    fn sync_chr(&mut self) {
        let r = self.regs;
        let weird = self.outer[3] & WEIRD != 0;
        // A 2 KiB bank: PPU A10 replaces the lowest bit, except in "weird"
        // mode, where the bit works and the second half shows bank 0.
        let pair = |bank: u8| if weird { [bank, 0] } else { [bank & !1, bank | 1] };
        let ([a, b], [c, d]) = (pair(r[0]), pair(r[1]));
        let mmc3 = [a, b, c, d, r[2], r[3], r[4], r[5]];
        let swap = if self.select & 0x80 != 0 { 4 } else { 0 };
        let [r0, _, r2, r3, ..] = self.outer;
        let upper = match self.wiring {
            Wiring::Original | Wiring::Revised | Wiring::TwoChips => usize::from(r0 & 0x30) << 4,
            Wiring::Small => usize::from(r0 & 0x30) << 4 | usize::from(r0 & 0x06) << 9,
            Wiring::ProtectedChr | Wiring::OneScreen => 0,
        };
        for slot in 0..8 {
            let page = mmc3[slot ^ swap];
            self.chr_pages[slot] = page;
            let low = if r3 & GNROM != 0 { usize::from(r2 & 0x0F) << 3 | slot } else { usize::from(page & 0x7F) };
            let a17 = if self.wiring == Wiring::TwoChips {
                0 // that line selects the PRG chip
            } else if r0 & CHR_A17_FIXED != 0 {
                usize::from(r0 & D) << 4
            } else {
                usize::from(page & 0x80)
            };
            self.base.set_chr_1k(slot, (upper | a17 | low) as isize);
        }
    }

    fn sync_mirroring(&mut self) {
        if self.base.header_mirroring == Mirroring::FourScreen {
            return;
        }
        let mirroring = if self.wiring == Wiring::OneScreen && self.outer[0] & ORDINARY_MIRRORING == 0 {
            single_screen(self.outer[0] & 0x10 != 0)
        } else {
            hv_mirroring(u8::from(self.horizontal))
        };
        self.base.set_mirroring(mirroring);
    }

    fn write_outer(&mut self, index: usize, mut value: u8) {
        if index == 2 {
            let old = self.outer[2];
            if old & 0x80 != 0 {
                // S: the bitmask and the lock itself stay.
                value = value & 0x0F | old & 0xF0;
            }
            // TTT, "ANDed with" the bits above the lowest in MMMM. The wiki
            // does not say which way round. NewRisingSun, who described these
            // boards, clears the bits whose mask bit is set (FCEUmm, 268.c);
            // anything else would leave a game that never sets them with one
            // bank.
            value &= !(old >> 3 & 0x0E);
        } else if self.outer[3] & (LOCK | GNROM) == LOCK {
            return;
        }
        if let Some(register) = self.outer.get_mut(index) {
            *register = value;
            self.sync();
        }
    }

    /// Where a pattern table address lands in the extra CHR RAM, if there.
    fn chr_ram_offset(&self, addr: u16) -> Option<usize> {
        if self.chr_ram.is_empty() || self.outer[4] & MIXED_CHR == 0 || addr >= 0x2000 {
            return None;
        }
        let page = self.chr_pages[usize::from(addr >> 10)];
        let offset = usize::from(page) * 0x400 + usize::from(addr & 0x3FF);
        ((page ^ self.outer[4]) & 0xFE == 0).then_some(offset % self.chr_ram.len())
    }

    fn ram_at(&self, addr: u16) -> bool {
        addr >= 0x6000 || addr >= 0x5000 && self.outer[3] & RAM_AT_5000 != 0
    }

    fn read_cpu(&self, addr: u16, open_bus: u8) -> u8 {
        if addr >= 0x8000 && addr & 1 != 0 && self.alternates_halves() {
            let slot = usize::from(addr >> 13 & 3);
            let offset = self.base.prg_map[slot] + A25 * 0x2000 + usize::from(addr & 0x1FFF);
            return self.base.prg_rom[offset % self.base.prg_rom.len()];
        }
        if addr < 0x8000 {
            return if self.ram_at(addr) { self.base.read_prg_ram(addr).unwrap_or(open_bus) } else { open_bus };
        }
        self.base.read_prg(addr)
    }

    fn restore_resources(&mut self, live: &mut Self) -> Result<(), String> {
        let wiring = (self.wiring, self.register_page, self.chr_ram.len());
        if wiring != (live.wiring, live.register_page, live.chr_ram.len()) {
            return Err("AA6023 board or CHR RAM differs".into());
        }
        Ok(())
    }
}

impl Mapper for Aa6023 {
    crate::mapper::impl_mapper_state!(restore_resources);

    fn base(&self) -> &CartBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut CartBase {
        &mut self.base
    }
    fn hooks(&self) -> crate::Hooks {
        // Where CHR A17 selects the program chip, the CPU sees what the PPU does.
        let ppu = if self.wiring == Wiring::TwoChips { PpuSync::Strict } else { PpuSync::A12Counter };
        crate::Hooks { audio: false, ppu, ..crate::Hooks::ALL }
    }
    fn name(&self) -> &'static str {
        "AA6023 (COOLBOY / MINDKIDS)"
    }

    fn cpu_read(&mut self, addr: u16, open_bus: u8) -> u8 {
        self.read_cpu(addr, open_bus)
    }
    fn cpu_peek(&self, addr: u16) -> u8 {
        self.read_cpu(addr, 0)
    }

    fn cpu_write(&mut self, addr: u16, value: u8) {
        if addr < 0x8000 {
            // The registers lie over the RAM: a write there reaches both.
            if self.ram_at(addr) {
                self.base.write_prg_ram(addr, value);
            }
            if addr >> 12 == self.register_page {
                self.write_outer(usize::from(addr & 7), value);
            }
            return;
        }
        match addr & 0xE001 {
            0x8000 => {
                self.select = value;
                self.sync();
            }
            0x8001 => {
                self.regs[usize::from(self.select & 7)] = value;
                self.sync();
            }
            0xA000 => {
                self.horizontal = value & 1 != 0;
                self.sync_mirroring();
            }
            // This clone has no write protection: bit 6 does nothing.
            0xA001 => self.base.prg_ram_enabled = value & 0x80 != 0,
            _ => self.irq.write(addr, value),
        }
    }

    fn ppu_peek(&self, addr: u16) -> u8 {
        match self.chr_ram_offset(addr) {
            Some(offset) => self.chr_ram[offset],
            None => self.base.ppu_read(addr),
        }
    }

    fn ppu_read(&mut self, addr: u16) -> u8 {
        self.ppu_peek(addr)
    }

    fn ppu_write(&mut self, addr: u16, value: u8) {
        if let Some(offset) = self.chr_ram_offset(addr) {
            self.chr_ram[offset] = value;
            return;
        }
        let protected = self.wiring == Wiring::ProtectedChr && self.outer[0] & CHR_PROTECT != 0;
        if addr >= 0x2000 || !protected {
            self.base.ppu_write(addr, value);
        }
    }

    fn ppu_bus_address(&mut self, addr: u16) {
        self.irq.address(addr);
        if self.wiring == Wiring::TwoChips {
            let before = self.chr_lines();
            self.ppu_page = (addr >> 10) as u8 & 7;
            if (before ^ self.chr_lines()) & 0xC0 != 0 {
                self.sync_prg();
            }
        }
    }

    fn cpu_clock(&mut self) {
        self.irq.a12.clock();
    }

    fn cpu_clocks(&mut self, count: u32) {
        self.irq.a12.clock_many(count);
    }

    fn clocks_to_irq(&self) -> Option<u32> {
        self.irq.clocks_left()
    }

    fn irq(&self) -> bool {
        self.irq.pending
    }

    fn reset(&mut self, _soft: bool) {
        self.restart();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIB: usize = 1 << 20;

    /// A board with `prg` bytes of PRG ROM and `chr_rom` bytes of CHR ROM or
    /// (0) 256 KiB of CHR RAM.
    fn info(submapper: u8, prg: usize, chr_rom: usize) -> RomInfo {
        let mut info = super::super::tests::info(268, submapper, 2, 0);
        info.prg_rom = vec![0; prg];
        info.chr_rom = vec![0; chr_rom];
        info.chr_ram_size = if chr_rom == 0 { 256 << 10 } else { 0 };
        info
    }

    fn board(submapper: u8, prg: usize, chr_rom: usize) -> Aa6023 {
        Aa6023::new(&info(submapper, prg, chr_rom)).unwrap()
    }

    /// The first address of the registers, as the wiki lists it.
    fn registers(submapper: u8) -> u16 {
        match submapper {
            0 | 4 | 6 | 8 | 10 => 0x6000,
            2 => 0x7000,
            _ => 0x5000,
        }
    }

    impl Aa6023 {
        fn outer(&mut self, index: u16, value: u8) {
            let base = registers(self.base.submapper);
            self.cpu_write(base + index, value);
        }
        fn mmc3(&mut self, register: u8, value: u8) {
            let layout = self.select & 0xC0;
            self.cpu_write(0x8000, layout | register);
            self.cpu_write(0x8001, value);
        }
        fn prg_banks(&self) -> [usize; 4] {
            self.base.prg_map.map(|offset| offset / 0x2000)
        }
        fn chr_banks(&self) -> [usize; 8] {
            self.base.chr_map.map(|offset| offset / 0x400)
        }
    }

    const SUBMAPPERS: std::ops::Range<u8> = 0..12;

    #[test]
    fn undescribed_submappers_are_refused() {
        for submapper in 0..16 {
            assert_eq!(Aa6023::new(&info(submapper, MIB, 0)).is_some(), submapper < 12, "{submapper}");
            let created = super::super::create(&info(submapper, MIB, 0));
            assert_eq!(created.is_ok(), submapper < 12, "{submapper}");
        }
    }

    #[test]
    fn after_reset_it_is_an_mmc3() {
        for submapper in SUBMAPPERS {
            // PRG A19 and A20 come from the registers (0) after reset, A17 and
            // A18 from the MMC3: the last bank is in the first 512 KiB.
            let mut m = board(submapper, 2 * MIB, 0);
            assert_eq!(m.prg_banks(), [0, 1, 0x3E, 0x3F], "{submapper}");
            m.mmc3(6, 0x2A);
            m.mmc3(7, 0x15);
            assert_eq!(m.prg_banks(), [0x2A, 0x15, 0x3E, 0x3F], "{submapper}");
            m.cpu_write(0x8000, 0x40);
            assert_eq!(m.prg_banks(), [0x3E, 0x15, 0x2A, 0x3F], "{submapper}");
            m.cpu_write(0x8000, 0x00);
            for (register, bank) in [(0, 0x21), (1, 0x32), (2, 0x43), (3, 0x54), (4, 0x65), (5, 0x76)] {
                m.mmc3(register, bank);
            }
            let banks = [0x20, 0x21, 0x32, 0x33, 0x43, 0x54, 0x65, 0x76];
            assert_eq!(m.chr_banks(), banks, "{submapper}");
            m.cpu_write(0x8000, 0x80);
            let swapped = [0x43, 0x54, 0x65, 0x76, 0x20, 0x21, 0x32, 0x33];
            assert_eq!(m.chr_banks(), swapped, "{submapper}");
        }
    }

    /// Every bit that offers a PRG address line, with all lines above A16
    /// taken from the registers.
    #[test]
    fn prg_offset_bits_drive_the_documented_lines() {
        // (register, bit, PRG address line)
        type Lines = &'static [(u16, u8, u8)];
        let low: Lines = &[(0, 0, 17), (0, 1, 18), (0, 2, 19)];
        let original: Lines = &[(1, 4, 20), (1, 2, 21), (1, 3, 22), (0, 4, 23), (0, 5, 24)];
        let revised: Lines = &[(1, 3, 20), (1, 2, 21), (1, 1, 22), (0, 4, 23), (0, 5, 24)];
        let small: Lines = &[(0, 4, 20), (0, 5, 21)];
        let protected: Lines = &[(1, 4, 20)];
        let one_screen: Lines = &[(1, 4, 20), (1, 2, 21), (1, 3, 22)];
        for submapper in SUBMAPPERS {
            // Not the chip select of 6/7, which would add another half.
            let upper = match submapper / 2 {
                0 | 3 => original,
                1 => revised,
                2 => small,
                4 => protected,
                _ => one_screen,
            };
            let mut expected = std::collections::BTreeMap::new();
            for &(register, bit, line) in low.iter().chain(upper) {
                expected.insert((register, bit), 1usize << (line - 13));
            }
            let mut m = board(submapper, 32 * MIB, 0);
            for register in 0..2 {
                for bit in 0..8 {
                    // The mask bits have their own test.
                    if matches!((register, bit), (0, 6 | 7) | (1, 5..=7)) {
                        continue;
                    }
                    let mut values = [PRG_A17_FIXED | CHR_A17_FIXED, PRG_A18_FIXED];
                    values[usize::from(register)] |= 1 << bit;
                    m.outer(0, values[0]);
                    m.outer(1, values[1]);
                    let mut line = expected.get(&(register, bit)).copied().unwrap_or(0);
                    if submapper / 2 == 3 {
                        // 16 MiB per chip: A24 does not exist, D is the chip.
                        line = (line % 0x800) | if (register, bit) == (0, 3) { 0x800 } else { 0 };
                    }
                    let banks = [line, line | 1, line | 0x0E, line | 0x0F];
                    assert_eq!(m.prg_banks(), banks, "submapper {submapper} $xxx{register} bit {bit}");
                }
            }
        }
    }

    /// B, G, H and I: who drives PRG A17 to A20, in both modes.
    #[test]
    fn prg_masks_choose_between_mmc3_and_offset() {
        for submapper in SUBMAPPERS {
            let mut m = board(submapper, 4 * MIB, 0);
            // The registers offer 0 on every line, the MMC3 1.
            m.mmc3(6, 0xFF);
            for gnrom in [0, GNROM] {
                for masks in 0..16u8 {
                    let bit = |n: u8, value: u8| if masks >> n & 1 != 0 { value } else { 0 };
                    m.outer(0, bit(0, PRG_A17_FIXED));
                    m.outer(1, bit(1, PRG_A18_FIXED) | bit(2, PRG_A19_MMC3) | bit(3, PRG_A20_MMC3));
                    m.outer(3, gnrom);
                    let mmc3 = [masks & 1 == 0, masks & 2 == 0, masks & 4 != 0, masks & 8 != 0];
                    let lines = (0..4).filter(|&i| mmc3[i]).fold(0, |lines, i| lines | 0x10 << i);
                    let low = if gnrom != 0 { 0 } else { 0x0F };
                    assert_eq!(m.prg_banks()[0], lines | low, "submapper {submapper} {gnrom} {masks:04b}");
                }
            }
        }
    }

    #[test]
    fn gnrom_mode_takes_the_low_lines_from_the_registers_and_the_cpu() {
        for submapper in SUBMAPPERS {
            let mut m = board(submapper, 2 * MIB, 0);
            // L is upside down and elsewhere on 2/3.
            let (whole, half) = if submapper / 2 == 1 { (0x00, 0x10) } else { (0x02, 0x00) };
            m.mmc3(6, 0x0F);
            m.mmc3(7, 0x0F);
            m.outer(0, PRG_A17_FIXED | 0x01);
            for (value, banks) in [
                // QQR = 101: A16 and A14, or without A14 for 32 KiB.
                (half | PRG_A18_FIXED, [0x1A, 0x1B, 0x1A, 0x1B]),
                (whole | PRG_A18_FIXED, [0x18, 0x19, 0x1A, 0x1B]),
            ] {
                m.outer(1, value);
                m.outer(3, GNROM | 0x0A);
                assert_eq!(m.prg_banks(), banks, "submapper {submapper} {value:02x}");
            }
            m.outer(3, 0x0A); // back to the MMC3: QQR do nothing
            assert_eq!(m.prg_banks(), [0x1F, 0x1F, 0x1E, 0x1F], "submapper {submapper}");
        }
    }

    #[test]
    fn chr_offset_bits_drive_the_documented_lines() {
        for submapper in SUBMAPPERS {
            let mut m = board(submapper, 2 * MIB, 4 * MIB);
            for bit in 0..8 {
                m.outer(0, CHR_A17_FIXED | 1 << bit);
                // CHR A17 to A21 as bits 7 to 11 of a 1 KiB bank.
                let line = match (submapper / 2, bit) {
                    (3, 3) => 0, // selects the PRG chip
                    (_, 3) => 0x80,
                    (0..=3, 4) => 0x100,
                    (0..=3, 5) => 0x200,
                    (2, 1) => 0x400,
                    (2, 2) => 0x800,
                    _ => 0,
                };
                assert_eq!(m.chr_banks()[4], line | 4, "submapper {submapper} bit {bit}");
            }
        }
    }

    /// A and D.
    #[test]
    fn chr_a17_comes_from_the_mmc3_or_from_bit_3() {
        for submapper in SUBMAPPERS.filter(|sub| sub / 2 != 3) {
            let mut m = board(submapper, 2 * MIB, 0);
            m.mmc3(2, 0x81);
            for (value, gnrom, mmc3) in [(0x00, 0x80, 0x81), (0x08, 0x80, 0x81), (0x80, 0x00, 0x01), (0x88, 0x80, 0x81)]
            {
                m.outer(0, value);
                m.outer(3, 0);
                assert_eq!(m.chr_banks()[4], mmc3, "submapper {submapper} {value:02x}");
                m.outer(3, GNROM);
                assert_eq!(m.chr_banks()[4], gnrom | 4, "submapper {submapper} {value:02x}");
            }
        }
    }

    #[test]
    fn gnrom_mode_takes_chr_a13_to_a16_from_register_2() {
        for submapper in SUBMAPPERS {
            let mut m = board(submapper, 2 * MIB, 0);
            m.outer(3, GNROM);
            for bank in 0..16 {
                m.outer(2, bank);
                let first = usize::from(bank) * 8;
                assert_eq!(m.chr_banks(), std::array::from_fn(|slot| first + slot), "submapper {submapper}");
            }
        }
    }

    /// T hides bits of later writes; S keeps S and T.
    #[test]
    fn the_chr_bitmask_applies_to_later_writes_and_can_be_locked() {
        let mut m = board(0, 2 * MIB, 0);
        m.outer(3, GNROM);
        let mut bank = |value| {
            m.outer(2, value);
            m.chr_banks()[0] / 8
        };
        assert_eq!(bank(0x0F), 15);
        assert_eq!(bank(0x68), 8); // mask A16 and A15 from now on
        assert_eq!(bank(0x6F), 3);
        assert_eq!(bank(0x1F), 3); // replaces the mask by A14
        assert_eq!(bank(0x9F), 13); // the same mask, locked
        assert_eq!(bank(0x0F), 13);
        assert_eq!(bank(0x72), 0);
        assert_eq!(bank(0x0F), 13);
        m.reset(true);
        m.outer(3, GNROM);
        m.outer(2, 0x0F);
        assert_eq!(m.chr_banks()[0], 15 * 8);
    }

    #[test]
    fn the_lock_closes_all_registers_but_2_and_only_in_mmc3_mode() {
        for submapper in SUBMAPPERS {
            let mut m = board(submapper, 2 * MIB, 0);
            m.outer(3, LOCK | GNROM);
            m.outer(3, LOCK);
            assert_eq!(m.outer[3], LOCK, "not locked in GNROM mode");
            for register in 0..6 {
                m.outer(register, 0x05);
            }
            assert_eq!(m.outer, [0, 0, 5, LOCK, 0, 0], "submapper {submapper}");
            m.reset(true);
            for register in 0..8 {
                m.outer(register, 0x05);
            }
            assert_eq!(m.outer, [5; 6], "reset opens the lock, submapper {submapper}");
        }
    }

    #[test]
    fn registers_answer_in_one_page_every_8_bytes() {
        for submapper in SUBMAPPERS {
            let base = registers(submapper);
            for page in 4..8u16 {
                for offset in [0x20, 0x7F8, 0xFF8] {
                    let mut m = board(submapper, 2 * MIB, 0);
                    m.cpu_write(page << 12 | offset, 0x47);
                    let expected = if page << 12 == base { 0x47 } else { 0 };
                    assert_eq!(m.outer, [expected, 0, 0, 0, 0, 0], "submapper {submapper} page {page}");
                }
            }
        }
    }

    #[test]
    fn ram_is_independent_of_the_registers_over_it() {
        for submapper in SUBMAPPERS {
            let mut i = info(submapper, 2 * MIB, 0);
            i.prg_ram_size = 0x2000;
            let mut m = Aa6023::new(&i).unwrap();
            let at = registers(submapper).max(0x6000);
            m.cpu_write(at, 0x01);
            assert_eq!(m.cpu_read(at, 0xAD), 0xAD, "disabled after reset");
            m.cpu_write(0xA001, 0xC0); // enabled, and write protection does not exist
            assert_eq!(m.cpu_read(at, 0xAD), 0, "submapper {submapper}: a disabled RAM was written");
            m.cpu_write(at, 0x02);
            assert_eq!(m.cpu_read(at, 0xAD), 0x02);
            if submapper & 1 == 0 {
                assert_eq!(m.outer[0], 0x02, "the register hears it as well");
            }
            // Z: the RAM answers at $5000-$5FFF as well, with the same 12 lines.
            m.cpu_write(0x7123, 0x5A);
            assert_eq!(m.cpu_read(0x5123, 0xAD), 0xAD);
            m.outer(3, RAM_AT_5000);
            assert_eq!(m.cpu_read(0x5123, 0xAD), 0x5A);
            m.cpu_write(0x5124, 0xA5);
            assert_eq!(m.cpu_read(0x7124, 0xAD), 0xA5);
            m.cpu_write(0xA001, 0);
            assert_eq!(m.cpu_read(0x5123, 0xAD), 0xAD);
        }
    }

    /// "Weird" modes: bank 0 at $C000 and $E000 and in the second half of the
    /// 2 KiB CHR banks, whose lowest bit counts.
    #[test]
    fn weird_modes() {
        let mut m = board(0, 2 * MIB, 0);
        for (register, bank) in [(0, 0x85), (1, 0x86), (2, 0x87), (6, 0x18), (7, 0x19)] {
            m.mmc3(register, bank);
        }
        m.outer(3, WEIRD);
        assert_eq!(m.prg_banks(), [0x18, 0x19, 0, 0]);
        assert_eq!(m.chr_banks()[..5], [0x85, 0, 0x86, 0, 0x87]);
        m.cpu_write(0x8000, 0x40); // "ignored when the PRG mode is inverted"
        assert_eq!(m.prg_banks(), [0x3E, 0x19, 0x18, 0x3F]);
        // With GNROM only the lines the masks leave to the MMC3 show it.
        m.cpu_write(0x8000, 0x00);
        m.outer(3, WEIRD | GNROM);
        assert_eq!(m.prg_banks(), [0x10, 0x11, 0, 1]);
        assert_eq!(m.chr_banks()[..5], [0x80, 1, 0x82, 3, 0x84]);
    }

    #[test]
    fn mega_unrom_banks_the_program_with_the_chr_registers() {
        let mut m = board(1, 2 * MIB, 0);
        m.outer(1, PRG_A19_MMC3);
        m.mmc3(6, 0x7A);
        m.mmc3(7, 0x7B);
        for lines in 0..4u8 {
            for register in 0..6 {
                m.mmc3(register, lines << 6);
            }
            m.outer(5, MEGA_UNROM);
            let high = usize::from(lines) << 5;
            assert_eq!(m.prg_banks(), [high | 0x1A, high | 0x1B, high | 0x1E, high | 0x1F]);
            m.outer(5, !MEGA_UNROM); // the other bits do nothing known
            assert_eq!(m.prg_banks(), [0x7A, 0x7B, 0x7E, 0x7F]);
        }
    }

    #[test]
    fn register_4_puts_ram_among_the_chr_rom() {
        let mut i = info(0, 2 * MIB, 256 << 10);
        i.chr_rom.fill(0x77);
        i.chr_ram_size = 0x800;
        let mut m = Aa6023::new(&i).unwrap();
        m.mmc3(0, 0x08);
        m.mmc3(2, 0x09);
        m.mmc3(3, 0x0A);
        for addr in [0x0000, 0x0400, 0x1400] {
            m.ppu_write(addr, 1);
            assert_eq!(m.ppu_read(addr), 0x77, "CHR ROM only");
        }
        m.outer(4, 0x08 | MIXED_CHR); // pages 8 and 9, as on mapper 74
        m.ppu_write(0x0001, 1);
        m.ppu_write(0x0401, 2);
        m.ppu_write(0x1401, 3);
        assert_eq!([0x0001, 0x0401, 0x1001, 0x1401].map(|a| m.ppu_read(a)), [1, 2, 2, 0x77]);
        m.ppu_write(0x2001, 9);
        assert_eq!(m.ppu_read(0x2001), 9, "nametables are not CHR");
        let saved = m.save_state();
        m.ppu_write(0x0001, 5);
        m.load_state(&saved).unwrap();
        assert_eq!(m.ppu_read(0x0001), 1);
        m.outer(4, 0x08);
        assert_eq!(m.ppu_read(0x0001), 0x77);
    }

    /// Submappers 6/7. The two halves of the image are the two chips.
    #[test]
    fn two_chips_are_selected_by_bit_3_or_by_the_ppu() {
        for submapper in [6, 7] {
            let mut m = board(submapper, 2 * MIB, 0);
            assert_eq!(m.hooks().ppu, PpuSync::Strict);
            assert_eq!(m.prg_banks(), [0, 1, 0x3E, 0x3F]);
            m.outer(0, CHR_A17_FIXED | D);
            assert_eq!(m.prg_banks(), [0x80, 0x81, 0xBE, 0xBF]);
            m.outer(0, D); // D without A: the MMC3's CHR A17 counts
            assert_eq!(m.prg_banks(), [0, 1, 0x3E, 0x3F]);
            m.mmc3(3, 0x85); // $1400-$17FF
            for (addr, first) in [(0x1000, 0), (0x1400, 0x80), (0x2400, 0), (0x3400, 0x80), (0x0000, 0)] {
                m.ppu_bus_address(addr);
                assert_eq!(m.prg_banks()[0], first, "PPU at {addr:04X}");
            }
            assert_eq!(m.chr_banks()[5], 5, "CHR A17 does not reach the CHR RAM");
        }
    }

    #[test]
    fn chr_ram_of_submappers_8_and_9_can_be_protected() {
        for submapper in SUBMAPPERS {
            let mut m = board(submapper, 2 * MIB, 0);
            m.ppu_write(0x0010, 1);
            m.outer(0, CHR_PROTECT);
            m.ppu_write(0x0010, 2);
            m.ppu_write(0x2010, 3);
            assert_eq!(m.ppu_read(0x2010), 3);
            m.outer(0, 0);
            // Elsewhere the bit is a line that a 256 KiB RAM does not have.
            assert_eq!(m.ppu_read(0x0010), if submapper / 2 == 4 { 1 } else { 2 }, "submapper {submapper}");
        }
    }

    #[test]
    fn one_screen_mirroring_of_submappers_10_and_11() {
        for submapper in SUBMAPPERS {
            let mut m = board(submapper, 2 * MIB, 0);
            m.cpu_write(0xA000, 0);
            let has_it = submapper / 2 == 5;
            for (value, one_screen) in [(0x00, Mirroring::SingleScreenA), (0x10, Mirroring::SingleScreenB)] {
                m.outer(0, value);
                let expected = if has_it { one_screen } else { Mirroring::Vertical };
                assert_eq!(m.base.mirroring, expected, "submapper {submapper}");
                m.outer(0, value | ORDINARY_MIRRORING);
                assert_eq!(m.base.mirroring, Mirroring::Vertical);
                m.cpu_write(0xA000, 1);
                assert_eq!(m.base.mirroring, Mirroring::Horizontal);
                m.cpu_write(0xA000, 0);
            }
        }
    }

    /// YH2018A: SC0 and SC1 choose the half, or CPU A0 does.
    #[test]
    fn a_64_mib_board_has_a_second_half() {
        let mut i = info(0, 64 * MIB, 0);
        for (half, value) in [(0, 0x11), (32 * MIB, 0x22)] {
            i.prg_rom[half + 0x4000..half + 0x6000].fill(value);
        }
        let mut m = Aa6023::new(&i).unwrap();
        m.mmc3(6, 2);
        let mut seen = |sc0: u8, sc1: u8| {
            m.outer(1, sc0);
            m.outer(3, sc1);
            [m.cpu_read(0x8000, 0), m.cpu_read(0x8001, 0), m.cpu_peek(0x9FFF)]
        };
        assert_eq!(seen(0, 0), [0x11, 0x22, 0x22]);
        assert_eq!(seen(0, SC1), [0x22; 3]);
        assert_eq!(seen(SC0, 0), [0x11; 3]);
        assert_eq!(seen(SC0, SC1), [0x11; 3]);
    }

    #[test]
    fn the_scanline_counter_is_the_mmc3s() {
        let mut m = board(8, MIB, 0);
        m.cpu_write(0xC000, 2);
        m.cpu_write(0xC001, 0);
        m.cpu_write(0xE001, 0);
        for line in 0..3 {
            assert!(!m.irq(), "line {line}");
            m.ppu_bus_address(0);
            m.cpu_clocks(20);
            m.ppu_bus_address(0x1000);
        }
        assert!(m.irq());
        m.cpu_write(0xE000, 0);
        assert!(!m.irq());
    }

    #[test]
    fn mapper_224_is_submapper_1() {
        let mut i = info(0, 2 * MIB, 0);
        (i.mapper, i.nes2, i.chr_ram_size) = (224, false, 0x2000);
        let mut m = Aa6023::new(&i).unwrap();
        assert_eq!((m.wiring, m.register_page), (Wiring::Original, 5));
        m.mmc3(2, 0xFF);
        assert_eq!(m.chr_banks()[4], 0xFF);
    }

    #[test]
    fn states_of_another_wiring_are_refused() {
        use crate::mapper::rejects;
        let mut m = board(0, MIB, 0);
        rejects(&mut m, |s| s.wiring = Wiring::Revised);
        rejects(&mut m, |s| s.register_page = 5);
        rejects(&mut m, |s| s.chr_ram = vec![0; 4]);
    }

    /// The PPU only reports changes of A12. If reset forgot that the line is
    /// high, the next address would look like a rise.
    #[test]
    fn reset_does_not_move_the_ppus_address_line() {
        for submapper in [0, 1, 8] {
            let mut m = board(submapper, MIB, 0);
            m.cpu_clocks(20);
            m.ppu_bus_address(0x1000);
            m.reset(true);
            for address in [0xC000, 0xC001, 0xE001] {
                m.cpu_write(address, 0);
            }
            m.cpu_clocks(20);
            m.ppu_bus_address(0x1FFF);
            assert!(!m.irq(), "still high");
            m.ppu_bus_address(0x0FFF);
            m.cpu_clocks(20);
            m.ppu_bus_address(0x1000);
            assert!(m.irq());
        }
    }
}
