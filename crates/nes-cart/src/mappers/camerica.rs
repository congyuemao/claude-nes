//! Camerica BF9093/BF9097 (71).
use super::{discrete::Discrete, single_screen};
use crate::{CartBase, RomInfo};

pub(super) fn new(info: &RomInfo) -> Discrete {
    let mut cart = Discrete::new(info, "Camerica", if info.nes2 { write } else { write_ines });
    cart.base.set_prg_16k(1, -1);
    if info.submapper == 1 {
        cart.base.set_mirroring(single_screen(false));
    }
    cart
}

fn write(base: &mut CartBase, addr: u16, value: u8) {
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
}

fn write_ines(base: &mut CartBase, addr: u16, value: u8) {
    // Legacy Fire Hawk writes $9000. Other Camerica games initialize $8000.
    if (0x9000..0xa000).contains(&addr) {
        base.set_mirroring(single_screen(value & 0x10 != 0));
    } else {
        write(base, addr, value);
    }
}
