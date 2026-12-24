//! Shared cartridge memory + bank mapping used by every mapper.
//!
//! A mapper only needs to keep its own registers and call the `set_*` helpers here to
//! re-point PRG / CHR / nametable windows. Reads and writes then go through the maps.
//!
//! * PRG ROM window `$8000-$FFFF` is split into four 8 KiB slots.
//! * PRG RAM window `$6000-$7FFF` is one 8 KiB slot.
//! * CHR window `$0000-$1FFF` (PPU) is split into eight 1 KiB slots.
//! * Nametables `$2000-$2FFF` (PPU, mirrored up to `$3EFF`) are four 1 KiB slots, each
//!   pointing into console CIRAM (2 KiB, or 4 KiB for four-screen carts).

use crate::rom::{ConsoleType, Mirroring, RomInfo};

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum NtSource {
    /// Page (0..=3) of CIRAM (pages 2/3 only exist on four-screen boards).
    Ciram(u8),
    /// 1 KiB page of CHR memory (used by e.g. Sunsoft-4, Namco 163).
    Chr(u32),
}

#[derive(serde::Serialize, serde::Deserialize, Clone)]
pub struct CartBase {
    pub mapper_id: u16,
    pub submapper: u8,
    #[serde(skip)]
    pub prg_rom: Vec<u8>,
    // CHR RAM travels separately so CHR ROM never enters the state.
    #[serde(skip)]
    pub chr: Vec<u8>,
    pub chr_is_ram: bool,
    pub prg_ram: Vec<u8>,
    pub battery: bool,
    /// Battery-backed part of `prg_ram` (volatile RAM comes first, e.g. SOROM's second
    /// 8 KiB bank is the one with the battery).
    pub battery_offset: usize,
    pub battery_len: usize,
    pub ciram: Vec<u8>,
    pub prg_map: [usize; 4],
    pub prg_ram_offset: usize,
    pub prg_ram_enabled: bool,
    pub prg_ram_writable: bool,
    pub chr_map: [usize; 8],
    pub nt_map: [NtSource; 4],
    pub mirroring: Mirroring,
    pub header_mirroring: Mirroring,
    /// A Vs. cabinet: it has four nametables of its own, and the board's
    /// mirroring outputs lead nowhere.
    #[serde(skip)]
    pub in_cabinet: bool,
}

// Bank maps normally address a complete page. NES 2.0 also permits devices
// smaller than a page, which mirror within it. Only those reads need a divide.
#[inline]
fn read_mapped(memory: &[u8], offset: usize) -> u8 {
    memory.get(offset).copied().unwrap_or_else(|| memory[offset % memory.len()])
}

#[inline]
fn write_mapped(memory: &mut [u8], offset: usize, value: u8) {
    let len = memory.len();
    match memory.get_mut(offset) {
        Some(byte) => *byte = value,
        None => memory[offset % len] = value,
    }
}

/// Where a nametable address lands: CIRAM, or a page of CHR memory.
enum NtCell {
    Ciram(usize),
    Chr(usize),
}

impl CartBase {
    /// Players up to v0.4.0 had two nametables in a cabinet. Give a state of
    /// theirs four that show the same.
    pub(crate) fn extend_nametables(&mut self, live: &Self) {
        if !live.in_cabinet || self.ciram.len() != 0x800 || live.ciram.len() != 0x1000 {
            return;
        }
        let pages = self.nt_map.map(|source| match source {
            NtSource::Ciram(page @ 0..=1) => usize::from(page),
            _ => 0,
        });
        self.ciram = pages.iter().flat_map(|page| self.ciram[page * 0x400..][..0x400].to_vec()).collect();
        self.set_mirroring(Mirroring::FourScreen);
        self.header_mirroring = Mirroring::FourScreen;
    }

    pub(crate) fn check_memory(&self, live: &Self, chr_ram: &[u8]) -> Result<(), String> {
        if self.mapper_id != live.mapper_id
            || self.submapper != live.submapper
            || self.chr_is_ram != live.chr_is_ram
            || chr_ram.len() != if live.chr_is_ram { live.chr.len() } else { 0 }
            || self.prg_ram.len() != live.prg_ram.len()
            || self.ciram.len() != live.ciram.len()
            || self.prg_map.iter().any(|&p| p % 0x2000 != 0 || p / 0x2000 >= live.prg_banks_8k())
            || self.chr_map.iter().any(|&p| p % 0x400 != 0 || p / 0x400 >= live.chr_banks_1k())
            || !self.prg_ram_offset.is_multiple_of(0x2000)
            || self.prg_ram_offset / 0x2000 >= (live.prg_ram.len() / 0x2000).max(1)
            || self.nt_map.iter().any(|source| match *source {
                NtSource::Ciram(page) => usize::from(page) >= live.ciram.len() / 0x400,
                // CHR selectors are raw chip pins and can mirror smaller ROMs.
                NtSource::Chr(page) => match live.mapper_id {
                    19 | 24 | 26 | 68 => page > 255,
                    30 => page as usize >= live.chr_banks_1k(),
                    _ => true,
                },
            })
        {
            return Err("Mapper or cartridge memory configuration differs".into());
        }
        Ok(())
    }

    pub(crate) fn attach_memory(&mut self, live: &mut Self, chr_ram: Vec<u8>) {
        // Save files belong to the installed board, even for older states.
        self.battery = live.battery;
        self.battery_offset = live.battery_offset;
        self.battery_len = live.battery_len;
        self.in_cabinet = live.in_cabinet;
        self.prg_rom = std::mem::take(&mut live.prg_rom);
        self.chr = if self.chr_is_ram {
            chr_ram
        } else {
            std::mem::take(&mut live.chr)
        };
    }

    pub fn new(info: &RomInfo) -> Self {
        let chr_is_ram = info.chr_rom.is_empty();
        let chr = if chr_is_ram {
            vec![0u8; info.total_chr_ram().max(0x2000)]
        } else {
            info.chr_rom.clone()
        };
        let mut prg_ram = vec![0u8; info.total_prg_ram()];
        if let Some(trainer) = &info.trainer {
            if prg_ram.len() < 0x2000 {
                prg_ram.resize(0x2000, 0);
            }
            prg_ram[0x1000..0x1200].copy_from_slice(trainer);
        }
        let ciram_size = if info.mirroring == Mirroring::FourScreen { 0x1000 } else { 0x800 };
        let mut base = CartBase {
            mapper_id: info.mapper,
            submapper: info.submapper,
            prg_rom: info.prg_rom.clone(),
            chr,
            chr_is_ram,
            battery_offset: info.prg_ram_size.min(prg_ram.len()),
            battery_len: if info.battery {
                info.prg_nvram_size.min(prg_ram.len().saturating_sub(info.prg_ram_size))
            } else {
                0
            },
            prg_ram,
            battery: info.battery,
            ciram: vec![0u8; ciram_size],
            prg_map: [0; 4],
            prg_ram_offset: 0,
            prg_ram_enabled: true,
            prg_ram_writable: true,
            chr_map: [0; 8],
            nt_map: [NtSource::Ciram(0); 4],
            mirroring: info.mirroring,
            header_mirroring: info.mirroring,
            in_cabinet: matches!(info.console_type, ConsoleType::VsSystem(_)),
        };
        base.set_prg_32k(0);
        base.set_chr_8k(0);
        base.set_mirroring(info.mirroring);
        base
    }

    // ------------------------------------------------------------------ sizes

    pub fn prg_banks_8k(&self) -> usize {
        (self.prg_rom.len() / 0x2000).max(1)
    }
    pub fn prg_banks_16k(&self) -> usize {
        (self.prg_rom.len() / 0x4000).max(1)
    }
    pub fn prg_banks_32k(&self) -> usize {
        (self.prg_rom.len() / 0x8000).max(1)
    }
    pub fn chr_banks_1k(&self) -> usize {
        (self.chr.len() / 0x400).max(1)
    }

    // ------------------------------------------------------------------ PRG mapping

    /// Map 8 KiB PRG bank `bank` (negative counts from the end: -1 = last bank) into
    /// slot 0..=3 (`$8000`, `$A000`, `$C000`, `$E000`).
    pub fn set_prg_8k(&mut self, slot: usize, bank: isize) {
        let n = self.prg_banks_8k() as isize;
        let b = bank.rem_euclid(n) as usize;
        self.prg_map[slot & 3] = b * 0x2000;
    }

    /// Map a 16 KiB PRG bank into `$8000` (slot 0) or `$C000` (slot 1).
    pub fn set_prg_16k(&mut self, slot: usize, bank: isize) {
        let b = if bank < 0 { self.prg_banks_16k() as isize + bank } else { bank };
        self.set_prg_8k(slot * 2, b * 2);
        self.set_prg_8k(slot * 2 + 1, b * 2 + 1);
    }

    pub fn set_prg_32k(&mut self, bank: isize) {
        let b = if bank < 0 { self.prg_banks_32k() as isize + bank } else { bank };
        for i in 0..4 {
            self.set_prg_8k(i, b * 4 + i as isize);
        }
    }

    /// Select the 8 KiB PRG RAM page visible at `$6000-$7FFF`.
    pub fn set_prg_ram_8k(&mut self, bank: usize) {
        if self.prg_ram.is_empty() {
            return;
        }
        let n = (self.prg_ram.len() / 0x2000).max(1);
        self.prg_ram_offset = (bank % n) * 0x2000;
    }

    // ------------------------------------------------------------------ CHR mapping

    pub fn set_chr_1k(&mut self, slot: usize, bank: isize) {
        let n = self.chr_banks_1k() as isize;
        let b = bank.rem_euclid(n) as usize;
        self.chr_map[slot & 7] = b * 0x400;
    }
    pub fn set_chr_2k(&mut self, slot: usize, bank: isize) {
        self.set_chr_1k(slot * 2, bank * 2);
        self.set_chr_1k(slot * 2 + 1, bank * 2 + 1);
    }
    pub fn set_chr_4k(&mut self, slot: usize, bank: isize) {
        for i in 0..4 {
            self.set_chr_1k(slot * 4 + i, bank * 4 + i as isize);
        }
    }
    pub fn set_chr_8k(&mut self, bank: isize) {
        for i in 0..8 {
            self.set_chr_1k(i, bank * 8 + i as isize);
        }
    }

    // ------------------------------------------------------------------ nametables

    pub fn set_mirroring(&mut self, m: Mirroring) {
        let m = if self.in_cabinet { Mirroring::FourScreen } else { m };
        self.mirroring = m;
        let pages: [u8; 4] = match m {
            Mirroring::Horizontal => [0, 0, 1, 1],
            Mirroring::Vertical => [0, 1, 0, 1],
            Mirroring::SingleScreenA => [0, 0, 0, 0],
            Mirroring::SingleScreenB => [1, 1, 1, 1],
            Mirroring::FourScreen => {
                if self.ciram.len() >= 0x1000 {
                    [0, 1, 2, 3]
                } else {
                    [0, 1, 0, 1]
                }
            }
        };
        for (i, p) in pages.iter().enumerate() {
            self.nt_map[i] = NtSource::Ciram(*p);
        }
    }

    pub fn set_nametable(&mut self, index: usize, src: NtSource) {
        self.nt_map[index & 3] = src;
    }

    // ------------------------------------------------------------------ access

    #[inline]
    pub fn read_prg(&self, addr: u16) -> u8 {
        let a = (addr as usize) & 0x7FFF;
        let off = self.prg_map[a >> 13] + (a & 0x1FFF);
        read_mapped(&self.prg_rom, off)
    }

    #[inline]
    pub fn read_prg_ram(&self, addr: u16) -> Option<u8> {
        if !self.prg_ram_enabled || self.prg_ram.is_empty() {
            return None;
        }
        Some(read_mapped(&self.prg_ram, self.prg_ram_offset + (addr as usize & 0x1FFF)))
    }

    #[inline]
    pub fn write_prg_ram(&mut self, addr: u16, value: u8) {
        if !self.prg_ram_enabled || !self.prg_ram_writable || self.prg_ram.is_empty() {
            return;
        }
        write_mapped(&mut self.prg_ram, self.prg_ram_offset + (addr as usize & 0x1FFF), value);
    }

    #[inline]
    pub fn read_chr(&self, addr: u16) -> u8 {
        let a = addr as usize & 0x1FFF;
        let off = self.chr_map[a >> 10] + (a & 0x3FF);
        read_mapped(&self.chr, off)
    }

    #[inline]
    pub fn write_chr(&mut self, addr: u16, value: u8) {
        if !self.chr_is_ram {
            return;
        }
        let a = addr as usize & 0x1FFF;
        write_mapped(&mut self.chr, self.chr_map[a >> 10] + (a & 0x3FF), value);
    }

    #[inline]
    fn nt_cell(&self, addr: u16) -> NtCell {
        let a = addr as usize & 0x0FFF;
        match self.nt_map[a >> 10] {
            NtSource::Ciram(page) => NtCell::Ciram(page as usize * 0x400 + (a & 0x3FF)),
            NtSource::Chr(page) => NtCell::Chr(page as usize * 0x400 + (a & 0x3FF)),
        }
    }

    #[inline]
    pub fn read_nt(&self, addr: u16) -> u8 {
        match self.nt_cell(addr) {
            NtCell::Ciram(off) => read_mapped(&self.ciram, off),
            NtCell::Chr(off) => read_mapped(&self.chr, off),
        }
    }

    #[inline]
    pub fn write_nt(&mut self, addr: u16, value: u8) {
        match self.nt_cell(addr) {
            NtCell::Ciram(off) => write_mapped(&mut self.ciram, off, value),
            NtCell::Chr(off) if self.chr_is_ram => write_mapped(&mut self.chr, off, value),
            NtCell::Chr(_) => {}
        }
    }

    /// Value seen when a discrete-logic mapper with bus conflicts is written:
    /// the ROM drives the bus at the same time, so the result is `value & rom`.
    #[inline]
    pub fn bus_conflict(&self, addr: u16, value: u8) -> u8 {
        value & self.read_prg(addr)
    }

    /// Default PPU read for `$0000-$3EFF`.
    #[inline]
    pub fn ppu_read(&self, addr: u16) -> u8 {
        let a = addr & 0x3FFF;
        if a < 0x2000 {
            self.read_chr(a)
        } else {
            self.read_nt(a)
        }
    }

    /// Default PPU write for `$0000-$3EFF`.
    #[inline]
    pub fn ppu_write(&mut self, addr: u16, value: u8) {
        let a = addr & 0x3FFF;
        if a < 0x2000 {
            self.write_chr(a, value)
        } else {
            self.write_nt(a, value)
        }
    }

    /// Default CPU read for `$4020-$FFFF`.
    #[inline]
    pub fn cpu_read(&self, addr: u16, open_bus: u8) -> u8 {
        match addr {
            0x8000..=0xFFFF => self.read_prg(addr),
            0x6000..=0x7FFF => self.read_prg_ram(addr).unwrap_or(open_bus),
            _ => open_bus,
        }
    }
}
