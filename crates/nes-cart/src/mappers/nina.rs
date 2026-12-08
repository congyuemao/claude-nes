//! AVE NINA-003/006 (79).
use super::discrete::Discrete;
use crate::RomInfo;

pub(super) fn new(info: &RomInfo) -> Discrete {
    Discrete::new(info, "NINA-003/006", |base, addr, value| {
        if addr & 0xe100 == 0x4100 {
            base.set_prg_32k(((value >> 3) & 1) as isize);
            base.set_chr_8k((value & 7) as isize);
        }
    })
}
