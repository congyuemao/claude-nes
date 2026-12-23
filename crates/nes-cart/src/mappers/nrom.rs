//! Mapper 0: NROM (no bank switching). https://www.nesdev.org/wiki/NROM

use crate::base::CartBase;
use crate::mapper::Mapper;
use crate::rom::RomInfo;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Nrom {
    base: CartBase,
}

impl Nrom {
    pub fn new(info: &RomInfo) -> Self {
        let mut base = CartBase::new(info);
        base.set_prg_16k(0, 0);
        base.set_prg_16k(1, -1);
        base.set_chr_8k(0);
        Nrom { base }
    }
}

impl Mapper for Nrom {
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
        "NROM"
    }
}
