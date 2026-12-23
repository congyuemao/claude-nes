//! Common bus interface for boards whose latches only change CartBase mappings.

use crate::{CartBase, Mapper, RomInfo};

type WriteRegister = fn(&mut CartBase, u16, u8);

// serde constructs a detached board. load_state reattaches the live decoder
// before the board can service a bus access.
fn detached_decoder() -> WriteRegister {
    |_, _, _| unreachable!("detached discrete board")
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Discrete {
    pub(super) base: CartBase,
    #[serde(skip)]
    name: &'static str,
    #[serde(skip, default = "detached_decoder")]
    write_register: WriteRegister,
}

impl Discrete {
    fn restore_resources(&mut self, live: &mut Self) -> Result<(), String> {
        self.name = live.name;
        self.write_register = live.write_register;
        Ok(())
    }

    pub(super) fn new(
        info: &RomInfo,
        name: &'static str,
        write_register: WriteRegister,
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
    crate::mapper::impl_mapper_state!(restore_resources);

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
        self.name
    }

    fn cpu_write(&mut self, addr: u16, value: u8) {
        if (0x6000..0x8000).contains(&addr) {
            self.base.write_prg_ram(addr, value);
        }
        (self.write_register)(&mut self.base, addr, value);
    }
}
