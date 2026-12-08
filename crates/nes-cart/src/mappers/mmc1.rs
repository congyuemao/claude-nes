//! MMC1B (SxROM). The active CHR register also drives the extra address pins on SO/SU/SXROM.
use super::mmc_mirroring;
use crate::{CartBase, Mapper, RomInfo};

pub(super) struct Mmc1 {
    base: CartBase,
    shift: u8,
    control: u8,
    chr: [u8; 2],
    prg: u8,
    ppu_a12: bool,
    // Number of M2 boundaries until another serial data write is allowed.
    inhibit: u8,
    chr_controls_cpu: bool,
    snrom: bool,
}

impl Mmc1 {
    pub(super) fn new(info: &RomInfo) -> Self {
        let base = CartBase::new(info);
        let snrom = base.chr.len() == 0x2000
            && base.prg_ram.len() == 0x2000
            && base.prg_rom.len() <= 0x40000
            && info.submapper != 5;
        let chr_controls_cpu = snrom || base.prg_ram.len() > 0x2000 || base.prg_rom.len() > 0x40000;
        let mut board = Self {
            base,
            shift: 0x10,
            control: 0x0c,
            chr: [0; 2],
            prg: 0,
            ppu_a12: false,
            inhibit: 0,
            chr_controls_cpu,
            snrom,
        };
        board.sync();
        board
    }

    fn sync_cpu(&mut self) {
        let pins = self.chr[usize::from(self.control & 0x10 != 0 && self.ppu_a12)];
        let outer = if self.base.prg_rom.len() > 0x40000 {
            pins & 0x10
        } else {
            0
        };
        let bank = (outer | (self.prg & 15)) as isize;
        if self.base.submapper == 5 {
            self.base.set_prg_32k(0);
        } else {
            match (self.control >> 2) & 3 {
                0 | 1 => self.base.set_prg_32k(bank >> 1),
                2 => {
                    self.base.set_prg_16k(0, outer as isize);
                    self.base.set_prg_16k(1, bank);
                }
                _ => {
                    self.base.set_prg_16k(0, bank);
                    let fixed = if self.base.prg_rom.len() > 0x40000 {
                        (outer | 15) as isize
                    } else {
                        -1
                    };
                    self.base.set_prg_16k(1, fixed);
                }
            }
        }
        let ram_bank = if self.base.prg_ram.len() > 0x4000 {
            (pins >> 2) & 3 // SXROM
        } else {
            (pins >> 3) & 1 // SOROM
        };
        self.base.set_prg_ram_8k(ram_bank as usize);
        self.base.prg_ram_enabled = self.prg & 0x10 == 0 && !(self.snrom && pins & 0x10 != 0);
    }

    fn sync(&mut self) {
        self.sync_cpu();
        self.base.set_mirroring(mmc_mirroring(self.control));
        if self.control & 0x10 == 0 {
            self.base.set_chr_8k((self.chr[0] >> 1) as isize);
        } else {
            self.base.set_chr_4k(0, self.chr[0] as isize);
            self.base.set_chr_4k(1, self.chr[1] as isize);
        }
    }
}

impl Mapper for Mmc1 {
    fn base(&self) -> &CartBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut CartBase {
        &mut self.base
    }
    fn name(&self) -> &'static str {
        "MMC1"
    }

    fn cpu_write(&mut self, addr: u16, value: u8) {
        let inhibited = self.inhibit != 0;
        self.inhibit = 2;
        if addr < 0x8000 {
            if addr >= 0x6000 {
                self.base.write_prg_ram(addr, value);
            }
            return;
        }
        if value & 0x80 != 0 {
            // Reset is asynchronous to the serial data write inhibit (Shinsenden).
            self.shift = 0x10;
            self.control |= 0x0c;
            self.sync();
        } else if !inhibited {
            let complete = self.shift & 1 != 0;
            self.shift = (self.shift >> 1) | ((value & 1) << 4);
            if complete {
                match (addr >> 13) & 3 {
                    0 => self.control = self.shift,
                    1 => self.chr[0] = self.shift,
                    2 => self.chr[1] = self.shift,
                    _ => self.prg = self.shift,
                }
                self.shift = 0x10;
                self.sync();
            }
        }
    }

    fn snoop_cpu_write(&mut self, _addr: u16, _value: u8) {
        self.inhibit = 2;
    }

    fn cpu_clock(&mut self) {
        self.inhibit = self.inhibit.saturating_sub(1);
    }

    fn ppu_bus_address(&mut self, addr: u16) {
        let a12 = addr & 0x1000 != 0;
        if self.ppu_a12 != a12 {
            self.ppu_a12 = a12;
            if self.chr_controls_cpu && self.control & 0x10 != 0 {
                self.sync_cpu();
            }
        }
    }

    fn reset(&mut self, soft: bool) {
        // The console's reset button is not wired to the MMC1. Software resets
        // the serial port with D7. Power-on selects a bootable fixed upper bank.
        if !soft {
            self.control = 0x0c;
            self.chr = [0; 2];
            self.prg = 0;
            self.shift = 0x10;
            self.ppu_a12 = false;
            self.inhibit = 0;
            self.sync();
        }
    }
}
