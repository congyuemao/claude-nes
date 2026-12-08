//! Common bus interface for boards whose latches only change CartBase mappings.

use crate::{CartBase, Mapper, RomInfo};

pub(super) struct Discrete {
    pub(super) base: CartBase,
    name: &'static str,
    write_register: fn(&mut CartBase, u16, u8),
}

impl Discrete {
    pub(super) fn new(
        info: &RomInfo,
        name: &'static str,
        write_register: fn(&mut CartBase, u16, u8),
    ) -> Self {
        let mut base = CartBase::new(info);
        // iNES assumes 8 KiB even for boards with no work RAM. Preserve explicit
        // NES 2.0 RAM, battery-backed RAM and trainers.
        base.prg_ram_enabled = info.nes2 || info.battery || info.trainer.is_some();
        Self {
            base,
            name,
            write_register,
        }
    }
}

impl Mapper for Discrete {
    fn base(&self) -> &CartBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut CartBase {
        &mut self.base
    }

    fn name(&self) -> &'static str {
        self.name
    }

    fn cpu_write(&mut self, addr: u16, value: u8) {
        if (0x6000..0x8000).contains(&addr) {
            self.base.write_prg_ram(addr, value);
        }
        (self.write_register)(&mut self.base, addr, value);
    }
}
