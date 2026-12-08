//! Camerica BF9093/BF9097 (71).
use super::{discrete::Discrete, single_screen};
use crate::RomInfo;

pub(super) fn new(info: &RomInfo) -> Discrete {
    let mut cart = Discrete::new(info, "Camerica", |base, addr, value| {
        match addr {
            0x8000..=0x9fff if base.submapper == 1 => {
                base.set_mirroring(single_screen(value & 0x10 != 0));
            }
            0xc000..=0xffff => {
                let mask = if base.submapper == 1 { 7 } else { 15 };
                base.set_prg_16k(0, (value & mask) as isize);
            }
            _ => {}
        }
    });
    cart.base.set_prg_16k(1, -1);
    if info.submapper == 1 {
        cart.base.set_mirroring(single_screen(false));
    }
    cart
}
