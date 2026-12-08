//! Color Dreams (11).
use super::discrete::Discrete;
use crate::RomInfo;

pub(super) fn new(info: &RomInfo) -> Discrete {
    Discrete::new(info, "Color Dreams", |base, addr, value| {
        if addr >= 0x8000 {
            let data = if base.submapper == 2 {
                base.bus_conflict(addr, value)
            } else {
                value
            };
            base.set_prg_32k((data & 3) as isize);
            base.set_chr_8k((data >> 4) as isize);
        }
    })
}
