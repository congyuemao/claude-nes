//! MMC3-family bank decoder, Namco 108 derivatives, and A12-clocked IRQ.
use super::a12::{A12, MMC3_MIN_LOW_CLOCKS};
use super::hv_mirroring;
use crate::{CartBase, Mapper, Mirroring, NtSource, RomInfo};

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, PartialEq, Eq)]
enum Board {
    Mmc3,
    Mmc6,
    Txsrom,
    Tqrom,
    Dxrom,
    PalZz,
    NesQj,
    Txc,
    Mapper189,
}

#[derive(serde::Serialize, serde::Deserialize, Default)]
pub(super) struct ScanlineIrq {
    latch: u8,
    counter: u8,
    reload: bool,
    just_reloaded: bool,
    enabled: bool,
    pub(super) pending: bool,
    pub(super) a12: A12,
    nec: bool,
}

impl ScanlineIrq {
    /// A write to `$C000-$FFFF`.
    pub(super) fn write(&mut self, addr: u16, value: u8) {
        match addr & 0xe001 {
            0xc000 => self.latch = value,
            0xc001 => self.request_reload(),
            0xe000 => {
                self.enabled = false;
                self.pending = false;
            }
            _ => self.enabled = true,
        }
    }

    fn request_reload(&mut self) {
        // $C001 raises counter bits immediately. The reload flip-flop cannot
        // re-arm in the interval immediately following a forced reload.
        self.counter |= if self.nec { 0xf0 } else { 0x80 };
        if !self.just_reloaded {
            self.reload = true;
        }
    }

    fn clock(&mut self) {
        let previous = self.counter;
        self.counter = if self.reload || previous == 0 {
            self.latch
        } else {
            previous - 1
        };
        self.just_reloaded = self.reload;
        self.reload = false;
        if self.enabled && self.counter == 0 && (!self.nec || previous != 0) {
            self.pending = true;
        }
    }

    /// Clocks until `pending` can be set, if it can.
    pub(super) fn clocks_left(&self) -> Option<u32> {
        if !self.enabled || self.pending {
            None
        } else if self.reload || self.counter == 0 {
            Some(1 + u32::from(self.latch))
        } else {
            Some(self.counter.into())
        }
    }

    pub(super) fn address(&mut self, addr: u16) {
        if self.a12.address(addr, MMC3_MIN_LOW_CLOCKS) {
            self.clock();
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Mmc3 {
    base: CartBase,
    board: Board,
    select: u8,
    regs: [u8; 8],
    outer: u8,
    // Unwrapped CHR pin values, including TxSROM/TQROM chip selects.
    chr_pages: [u8; 8],
    chr_ram: Vec<u8>,
    mmc6_protect: u8,
    irq: ScanlineIrq,
    /// iNES 1.0 mapper 4 images get the compatibility behaviour that Chinese
    /// translations and hacks expect: the $A001 RAM enable and write-protect bits
    /// are ignored, as FCEUX does; 4 KiB of extra RAM answers at $5000-$5FFF
    /// (stored after the 8 KiB at $6000, outside the battery-backed part); and
    /// bit 2 of a write to $5000 selects the upper 512 KiB for the two
    /// switchable PRG banks (kept in `outer`), which the 1 MiB RPG translations use.
    /// NES 2.0 images keep the real chip's behaviour. Derived from the header,
    /// so it is not part of save states.
    #[serde(skip)]
    ram_always_on: bool,
}

/// Size of the compatibility RAM at $5000-$5FFF (see `Mmc3::ram_always_on`).
const EXTRA_RAM: usize = 0x1000;

impl Mmc3 {
    const POWER_ON_BANKS: [u8; 8] = [0, 2, 4, 5, 6, 7, 0, 1];

    pub(super) fn new(info: &RomInfo) -> Self {
        let board = match (info.mapper, info.submapper) {
            (4, 1) => Board::Mmc6,
            (37, _) => Board::PalZz,
            (47, _) => Board::NesQj,
            // The two Thunder Warrior dumps use the 28-pin, IRQ-less PT8154.
            (189, _) if matches!(info.crc32, 0x3eea_372e | 0x1570_a0c8) => Board::Txc,
            (189, _) => Board::Mapper189,
            (118, _) => Board::Txsrom,
            (119, _) => Board::Tqrom,
            (76 | 88 | 95 | 154 | 206, _) => Board::Dxrom,
            _ => Board::Mmc3,
        };
        let ram_always_on = info.mapper == 4 && board == Board::Mmc3 && !info.nes2;
        let mut base = CartBase::new(info);
        if ram_always_on {
            base.prg_ram.resize(0x2000 + EXTRA_RAM, 0);
        }
        if board == Board::Mmc6 {
            if let Some(trainer) = &info.trainer {
                base.prg_ram[..0x200].copy_from_slice(trainer);
            }
            base.prg_ram.resize(0x400, 0);
        }
        base.prg_ram_enabled = match board {
            Board::Dxrom => info.battery || (info.nes2 && info.total_prg_ram() != 0),
            Board::Mmc3 => ram_always_on,
            _ => false,
        };
        let mut cart = Self {
            base,
            board,
            select: 0,
            regs: Self::POWER_ON_BANKS,
            outer: 0,
            chr_pages: [0; 8],
            chr_ram: if board == Board::Tqrom {
                vec![0; 0x2000]
            } else {
                Vec::new()
            },
            mmc6_protect: 0,
            ram_always_on,
            irq: ScanlineIrq {
                // MMC3A (NEC) and MMC6 share the "old" IRQ behaviour (mmc3_test 6-MMC6).
                nec: info.mapper == 4 && matches!(info.submapper, 1 | 4),
                ..Default::default()
            },
        };
        cart.sync_banks();
        cart
    }

    fn sync_banks(&mut self) {
        let r = self.regs;
        if self.base.mapper_id == 189 {
            self.base.set_prg_32k(self.outer as isize);
        } else if self.base.mapper_id == 206 && self.base.submapper == 1 {
            self.base.set_prg_32k(0);
        } else {
            let swap = if self.select & 0x40 == 0 { 0 } else { 2 };
            // Include the MMC3's fixed banks in the selected outer block.
            let (block, mask): (isize, isize) = match self.board {
                Board::PalZz => match self.outer & 7 {
                    0..=2 => (0, 7),
                    3 => (8, 7),
                    4..=6 => (16, 15),
                    _ => (24, 7),
                },
                Board::NesQj => (isize::from(self.outer & 1) << 4, 15),
                _ => (0, -1),
            };
            let upper = if self.ram_always_on && self.base.prg_rom.len() >= 0x100000 && self.outer & 4 != 0 {
                64
            } else {
                0
            };
            for (slot, bank) in [
                (swap, r[6] as isize | upper),
                (1, r[7] as isize | upper),
                (swap ^ 2, -2),
                (3, -1),
            ] {
                let bank = block | (bank & mask);
                self.base.set_prg_8k(slot, self.two_chip_prg_bank(bank));
            }
        }

        if self.base.mapper_id == 76 {
            for (slot, bank) in r[2..6].iter().enumerate() {
                self.base.set_chr_2k(slot, *bank as isize);
            }
            return;
        }

        let banks = [
            r[0] & !1,
            r[0] | 1,
            r[1] & !1,
            r[1] | 1,
            r[2],
            r[3],
            r[4],
            r[5],
        ];
        let swap = if self.select & 0x80 == 0 { 0 } else { 4 };
        for (i, bank) in banks.into_iter().enumerate() {
            let slot = i ^ swap;
            self.chr_pages[slot] = bank;
            let rom_bank = match self.board {
                Board::PalZz => (bank & 0x7f) | ((self.outer & 4) << 5),
                Board::NesQj => (bank & 0x7f) | ((self.outer & 1) << 7),
                Board::Txsrom => bank & 0x7f,
                Board::Tqrom => bank & 0x3f,
                Board::Dxrom if matches!(self.base.mapper_id, 88 | 154) && slot >= 4 => bank | 0x40,
                Board::Dxrom if self.base.mapper_id == 95 => bank & 31,
                _ => bank,
            };
            self.base.set_chr_1k(slot, rom_bank as isize);
            if self.base.mapper_id == 95 && slot < 4 {
                self.base
                    .set_nametable(slot, NtSource::Ciram((bank >> 5) & 1));
            }
            if self.board == Board::Txsrom && slot < 4 {
                self.base.set_nametable(slot, NtSource::Ciram(bank >> 7));
            }
        }
    }

    fn select_bank(&mut self, value: u8) {
        self.select = if self.board == Board::Dxrom {
            value & 7
        } else {
            value
        };
        if self.board == Board::Mmc6 && self.select & 0x20 == 0 {
            self.mmc6_protect = 0;
        }
        self.sync_banks();
    }

    fn bank_data(&mut self, value: u8) {
        let index = (self.select & 7) as usize;
        let mask = match (self.board, index) {
            (Board::Dxrom, 6 | 7) => 0x0f,
            // Boards with more than 512 KiB of PRG (Chinese MMC3 clones, as
            // FCEUX and Mesen emulate them) decode all 8 bank bits.
            (Board::Mmc3, 6 | 7) if self.base.prg_rom.len() > 0x80000 => 0xff,
            (Board::Dxrom, _) | (_, 6 | 7) => 0x3f,
            _ => 0xff,
        };
        self.regs[index] = value & mask;
        self.sync_banks();
    }

    fn protect(&mut self, value: u8) {
        if self.board == Board::Mmc6 {
            if self.select & 0x20 != 0 {
                self.mmc6_protect = value;
            }
        } else if !self.ram_always_on {
            self.base.prg_ram_enabled = value & 0x80 != 0;
            self.base.prg_ram_writable = value & 0x40 == 0;
        }
    }

    /// Images whose PRG size is not a power of two (e.g. 640 KiB = 512 + 128 KiB
    /// translations) are a large chip followed by a smaller one: the small chip
    /// answers, mirrored, for every bank in the upper half of the doubled range.
    /// Only iNES 1.0 mapper 4 images get this decode; others wrap at the image size.
    fn two_chip_prg_bank(&self, bank: isize) -> isize {
        let total = self.base.prg_banks_8k();
        if !self.ram_always_on || total.is_power_of_two() {
            return bank;
        }
        let large = 1usize << (usize::BITS - 1 - total.leading_zeros());
        let small = total - large;
        if !small.is_power_of_two() {
            return bank;
        }
        let b = (bank as usize) & (2 * large - 1);
        (if b < large { b } else { large + (b - large) % small }) as isize
    }

    fn restore_resources(&mut self, live: &mut Self) -> Result<(), String> {
        if self.board != live.board || self.chr_ram.len() != live.chr_ram.len() {
            return Err("MMC3 board or CHR RAM differs".into());
        }
        self.ram_always_on = live.ram_always_on;
        if self.ram_always_on {
            self.base.prg_ram_enabled = true;
            self.base.prg_ram_writable = true;
        }
        Ok(())
    }

    fn mmc6_permissions(&self, addr: u16) -> u8 {
        let shift = if addr & 0x200 == 0 { 4 } else { 6 };
        (self.mmc6_protect >> shift) & 3
    }

    fn read_cpu(&self, addr: u16, open_bus: u8) -> u8 {
        if self.ram_always_on && (0x5000..0x6000).contains(&addr) {
            return self.base.prg_ram[0x2000 + (addr as usize & 0xfff)];
        }
        if matches!(self.base.mapper_id, 37 | 47 | 189) && addr < 0x8000 {
            return open_bus;
        }
        if self.board == Board::Mmc6 && (0x6000..0x8000).contains(&addr) {
            if addr < 0x7000 || self.mmc6_protect & 0xa0 == 0 {
                return open_bus;
            }
            if self.mmc6_permissions(addr) & 2 == 0 {
                return 0;
            }
            return self.base.prg_ram[addr as usize & 0x3ff];
        }
        self.base.cpu_read(addr, open_bus)
    }

    fn tqrom_offset(&self, addr: u16) -> Option<usize> {
        if self.board != Board::Tqrom || addr >= 0x2000 {
            return None;
        }
        let bank = self.chr_pages[(addr >> 10) as usize];
        (bank & 0x40 != 0).then_some((bank as usize & 7) * 0x400 + (addr as usize & 0x3ff))
    }

    // A13 does not enter the CHR decoder. At $3000 TxSROM therefore
    // drives CIRAM A10 from the banks selected for pattern table 1.
    fn txsrom_upper_nt(&self, addr: u16) -> Option<usize> {
        if !(self.board == Board::Txsrom || self.base.mapper_id == 95)
            || !(0x3000..0x3f00).contains(&addr)
        {
            return None;
        }
        let bit = if self.base.mapper_id == 95 { 5 } else { 7 };
        let page = (self.chr_pages[(addr as usize >> 10) & 7] >> bit) & 1;
        Some(page as usize * 0x400 + (addr as usize & 0x3ff))
    }
}

impl Mapper for Mmc3 {
    fn save_state(&self) -> Vec<u8> {
        crate::mapper::encode(self, &self.base)
    }

    fn load_state(&mut self, data: &[u8]) -> Result<(), String> {
        let (mut saved, chr_ram): (Self, _) = crate::mapper::decode(data)?;
        // Quick saves made before the $5000 RAM existed lack its 4 KiB.
        if self.ram_always_on && saved.base.prg_ram.len() + EXTRA_RAM == self.base.prg_ram.len() {
            saved.base.prg_ram.resize(self.base.prg_ram.len(), 0);
        }
        saved.base.extend_nametables(&self.base);
        saved.base.check_memory(&self.base, &chr_ram)?;
        saved.restore_resources(self)?;
        saved.base.attach_memory(&mut self.base, chr_ram);
        *self = saved;
        Ok(())
    }

    fn base(&self) -> &CartBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut CartBase {
        &mut self.base
    }
    fn hooks(&self) -> crate::Hooks {
        crate::Hooks { audio: false, ppu: crate::PpuSync::A12Counter, ..crate::Hooks::ALL }
    }
    fn name(&self) -> &'static str {
        match self.board {
            Board::Mmc3 => "MMC3",
            Board::Mmc6 => "MMC6",
            Board::Txsrom => "TxSROM",
            Board::Tqrom => "TQROM",
            Board::Dxrom => "Namco 108",
            Board::PalZz => "PAL-ZZ",
            Board::NesQj => "NES-QJ",
            Board::Txc => "TXC 01-22017",
            Board::Mapper189 => "Mapper 189 (32 KiB PRG)",
        }
    }

    fn cpu_read(&mut self, addr: u16, open_bus: u8) -> u8 {
        self.read_cpu(addr, open_bus)
    }
    fn cpu_peek(&self, addr: u16) -> u8 {
        self.read_cpu(addr, 0)
    }

    fn cpu_write(&mut self, addr: u16, value: u8) {
        if self.base.mapper_id == 154 && addr >= 0x8000 {
            self.base
                .set_mirroring(super::single_screen(value & 64 != 0));
        }
        match addr {
            0x4020..=0x7fff if self.board == Board::Txc => {
                if addr & 0xe100 == 0x4100 {
                    self.outer = (value >> 4) & 3;
                    self.base.set_prg_32k(self.outer as isize);
                }
            }
            // Unidentified mapper 189 boards use either nibble in expansion
            // space or the WRAM window (NESdev's generalized decode).
            0x4020..=0x7fff if self.board == Board::Mapper189 => {
                self.outer = (value >> 4) | (value & 15);
                self.base.set_prg_32k(self.outer as isize);
            }
            0x6000..=0x7fff if matches!(self.board, Board::PalZz | Board::NesQj) => {
                if self.base.prg_ram_enabled && self.base.prg_ram_writable {
                    self.outer = value;
                    self.sync_banks();
                }
            }
            0x6000..=0x7fff if self.board == Board::Mmc6 => {
                if addr >= 0x7000 && self.mmc6_permissions(addr) == 3 {
                    self.base.prg_ram[addr as usize & 0x3ff] = value;
                }
            }
            0x5000..=0x5fff if self.ram_always_on => {
                self.base.prg_ram[0x2000 + (addr as usize & 0xfff)] = value;
                if addr == 0x5000 {
                    self.outer = value;
                    self.sync_banks();
                }
            }
            0x6000..=0x7fff => self.base.write_prg_ram(addr, value),
            0x8000..=0xffff => match addr & 0xe001 {
                0x8000 => self.select_bank(value),
                0x8001 => self.bank_data(value),
                _ if self.board == Board::Dxrom => {}
                0xa000 => {
                    let hardwired = self.board == Board::Txsrom
                        || self.base.header_mirroring == Mirroring::FourScreen
                        || (self.board == Board::Mmc3 && self.base.submapper == 2);
                    if !hardwired {
                        self.base.set_mirroring(hv_mirroring(value));
                    }
                }
                0xa001 => self.protect(value),
                _ => self.irq.write(addr, value),
            },
            _ => {}
        }
    }

    fn ppu_peek(&self, addr: u16) -> u8 {
        if let Some(i) = self.tqrom_offset(addr) {
            self.chr_ram[i]
        } else if let Some(i) = self.txsrom_upper_nt(addr) {
            self.base.ciram[i]
        } else {
            self.base.ppu_read(addr)
        }
    }

    fn ppu_read(&mut self, addr: u16) -> u8 {
        self.ppu_peek(addr)
    }

    fn ppu_write(&mut self, addr: u16, value: u8) {
        if let Some(i) = self.tqrom_offset(addr) {
            self.chr_ram[i] = value;
        } else if let Some(i) = self.txsrom_upper_nt(addr) {
            self.base.ciram[i] = value;
        } else {
            self.base.ppu_write(addr, value);
        }
    }

    fn ppu_bus_address(&mut self, addr: u16) {
        if !matches!(self.board, Board::Dxrom | Board::Txc) {
            self.irq.address(addr);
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

    fn reset(&mut self, soft: bool) {
        if soft {
            if matches!(self.board, Board::PalZz | Board::NesQj) {
                self.outer = 0;
                self.sync_banks();
            }
            return;
        }
        self.outer = 0;
        self.select = 0;
        self.regs = Self::POWER_ON_BANKS;
        self.irq = ScanlineIrq {
            nec: self.irq.nec,
            ..Default::default()
        };
        self.mmc6_protect = 0;
        if self.board != Board::Dxrom {
            self.base.prg_ram_enabled = self.ram_always_on;
            self.base.prg_ram_writable = true;
        }
        self.base.set_mirroring(self.base.header_mirroring);
        self.sync_banks();
    }
}

#[test]
fn restore_rejects_invalid_tqrom_memory_or_board() {
    use crate::mapper::rejects;
    let mut m = Mmc3::new(&super::tests::info(119, 0, 2, 1));
    rejects(&mut m, |s| s.chr_ram.clear());
    rejects(&mut m, |s| s.board = Board::Mmc6);
}
