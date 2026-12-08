//! Color Dreams (11) and AGCI 50282 (144).
use super::discrete::Discrete;
use crate::RomInfo;

pub(super) fn new(info: &RomInfo) -> Discrete {
    let name = if info.mapper == 144 {
        "AGCI 50282"
    } else {
        "Color Dreams"
    };
    Discrete::new(info, name, |base, addr, value| {
        if addr >= 0x8000 {
            let data = if base.mapper_id == 144 {
                // On D0 the PRG ROM wins even when the CPU drives a zero.
                base.bus_conflict(addr, value | 1)
            } else if base.submapper == 2 {
                base.bus_conflict(addr, value)
            } else {
                value
            };
            base.set_prg_32k((data & 3) as isize);
            base.set_chr_8k((data >> 4) as isize);
        }
    })
}
