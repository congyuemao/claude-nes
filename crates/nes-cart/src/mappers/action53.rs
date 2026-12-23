//! Action 53 (28).
use super::mmc_mirroring;
use crate::{CartBase, Mapper, RomInfo};

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Action53 {
    base: CartBase,
    select: u8,
    mode: u8,
    outer: u8,
    inner: u8,
}

impl Action53 {
    pub(super) fn new(info: &RomInfo) -> Self {
        let mut base = CartBase::new(info);
        if !info.nes2 && base.chr_is_ram {
            base.chr.resize(0x8000, 0);
        }
        base.prg_ram_enabled = false;
        let outer = (base.prg_banks_32k() - 1) as u8;
        let mut cart = Self {
            base,
            select: 0,
            mode: 0,
            outer,
            inner: 0,
        };
        cart.sync();
        cart
    }

    fn sync(&mut self) {
        let outer = (self.outer as isize) << 1;
        let inner = self.inner as isize;
        // In 16 KiB units, the inner bank supplies 1, 2, 3 or 4 low bits.
        let mask = (2 << ((self.mode >> 4) & 3)) - 1;
        let switched = (outer & !mask) | (inner & mask);
        match self.mode & 0x0c {
            0x08 => {
                self.base.set_prg_16k(0, outer);
                self.base.set_prg_16k(1, switched);
            }
            0x0c => {
                self.base.set_prg_16k(0, switched);
                self.base.set_prg_16k(1, outer | 1);
            }
            _ => self
                .base
                .set_prg_32k(((outer & !mask) >> 1) | (inner & (mask >> 1))),
        }
        self.base.set_mirroring(mmc_mirroring(self.mode));
    }
}

impl Mapper for Action53 {
    crate::mapper::impl_mapper_state!();

    fn base(&self) -> &CartBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut CartBase {
        &mut self.base
    }
    fn hooks(&self) -> crate::Hooks {
        crate::Hooks::NONE
    }
    fn name(&self) -> &'static str {
        "Action 53"
    }

    fn cpu_write(&mut self, addr: u16, value: u8) {
        match addr {
            0x5000..=0x5fff => self.select = value & 0x81,
            0x8000..=0xffff => {
                match self.select {
                    0 => self.base.set_chr_8k((value & 3) as isize),
                    1 => self.inner = value & 15,
                    0x80 => self.mode = value & 0x3f,
                    _ => self.outer = value,
                }
                if self.select < 2 && self.mode & 2 == 0 {
                    self.mode = (self.mode & !1) | ((value >> 4) & 1);
                }
                self.sync();
            }
            _ => {}
        }
    }

    fn reset(&mut self, soft: bool) {
        if !soft {
            self.select = 0;
            self.mode = 0;
            self.outer = (self.base.prg_banks_32k() - 1) as u8;
            self.inner = 0;
            self.base.set_chr_8k(0);
            self.sync();
        }
    }
}
