//! Jaleco J87 (87). D0 drives the high CHR bank bit.
use super::discrete::Discrete;
use crate::RomInfo;

pub(super) fn new(info: &RomInfo) -> Discrete {
    let mut cart = Discrete::new(info, "J87", |base, addr, value| {
        if (0x6000..0x8000).contains(&addr) {
            let bank = (value & 1) << 1 | (value & 2) >> 1;
            base.set_chr_8k(bank as isize);
        }
    });
    cart.base.prg_ram_enabled = false;
    cart
}
