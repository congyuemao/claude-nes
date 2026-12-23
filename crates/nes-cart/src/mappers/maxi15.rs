//! AVE D1012. The register clock is address-decoded on reads as well as writes.
use super::hv_mirroring;
use crate::{CartBase, Mapper, RomInfo};

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Maxi15 {
    base: CartBase,
    outer: u8,
    inner: u8,
}

impl Maxi15 {
    pub(super) fn new(info: &RomInfo) -> Self {
        let mut base = CartBase::new(info);
        base.prg_ram_enabled = false;
        let mut cart = Self {
            base,
            outer: 0,
            inner: 0,
        };
        cart.sync();
        cart
    }

    fn sync(&mut self) {
        let chip = isize::from((self.outer >> 5) & 1);
        let block = isize::from(self.outer & 15);
        let inner = isize::from(self.inner);
        let (prg, chr) = if self.outer & 0x40 == 0 {
            (block, (block << 2) | ((inner >> 4) & 3))
        } else {
            let pair = block & !1;
            (pair | (inner & 1), (pair << 2) | ((inner >> 4) & 7))
        };
        self.base.set_prg_32k((chip << 4) | prg);
        self.base.set_chr_8k((chip << 6) | chr);
        self.base.set_mirroring(hv_mirroring(self.outer >> 7));
    }

    fn latch(&mut self, addr: u16, data: u8) {
        match addr {
            0xff80..=0xff9f if self.outer & 0x3f == 0 => self.outer = data,
            0xffe8..=0xfff7 => self.inner = data,
            _ => return,
        }
        self.sync();
    }

    fn chip_drives(&self, size: usize) -> bool {
        self.outer & 0x20 == 0 || (self.outer & 0x10 == 0 && size > 0x80000)
    }

    fn prg_read(&self, addr: u16, open_bus: u8) -> u8 {
        if addr >= 0x8000 && self.chip_drives(self.base.prg_rom.len()) {
            self.base.read_prg(addr)
        } else {
            open_bus
        }
    }
}

impl Mapper for Maxi15 {
    crate::mapper::impl_mapper_state!();

    fn base(&self) -> &CartBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut CartBase {
        &mut self.base
    }
    fn hooks(&self) -> crate::Hooks {
        // Reads of the bank registers switch CHR banks too.
        crate::Hooks { ppu: crate::PpuSync::Strict, ..crate::Hooks::NONE }
    }
    fn name(&self) -> &'static str {
        "AVE D1012 (Maxi 15)"
    }

    fn cpu_peek(&self, addr: u16) -> u8 {
        self.prg_read(addr, 0)
    }

    fn cpu_read(&mut self, addr: u16, open_bus: u8) -> u8 {
        let data = self.prg_read(addr, open_bus);
        self.latch(addr, data);
        data
    }

    fn cpu_write(&mut self, addr: u16, value: u8) {
        if addr >= 0xff80 {
            self.latch(addr, value & self.prg_read(addr, 0xff));
        }
    }

    fn ppu_peek(&self, addr: u16) -> u8 {
        if addr < 0x2000 && !self.chip_drives(self.base.chr.len()) {
            addr as u8 // floating multiplexed PPU bus
        } else {
            self.base.ppu_read(addr)
        }
    }

    fn ppu_read(&mut self, addr: u16) -> u8 {
        self.ppu_peek(addr)
    }

    fn reset(&mut self, _: bool) {
        self.outer = 0;
        self.inner = 0;
        self.sync();
    }
}
