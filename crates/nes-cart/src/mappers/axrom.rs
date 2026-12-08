//! AxROM (7).
use super::{discrete::Discrete, single_screen};
use crate::RomInfo;

pub(super) fn new(info: &RomInfo) -> Discrete {
    let mut cart = Discrete::new(info, "AxROM", |base, addr, value| {
        if addr >= 0x8000 {
            let data = if base.submapper == 2 {
                base.bus_conflict(addr, value)
            } else {
                value
            };
            base.set_prg_32k((data & 15) as isize);
            base.set_mirroring(single_screen(data & 0x10 != 0));
        }
    });
    cart.base.set_mirroring(single_screen(false));
    cart
}
