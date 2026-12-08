//! CPROM (13). The two pattern tables can address the same physical RAM.
use super::discrete::Discrete;
use crate::{Mirroring, RomInfo};

pub(super) fn new(info: &RomInfo) -> Discrete {
    let mut cart = Discrete::new(info, "CPROM", |base, addr, value| {
        if addr >= 0x8000 {
            base.set_chr_4k(1, (base.bus_conflict(addr, value) & 3) as isize);
        }
    });
    cart.base.chr.resize(0x4000, 0);
    cart.base.chr_is_ram = true;
    cart.base.set_chr_4k(1, 0);
    cart.base.set_mirroring(Mirroring::Vertical);
    cart
}
