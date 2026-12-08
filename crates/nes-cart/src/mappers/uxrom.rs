//! UxROM (2), UN1ROM (94), and inverted UNROM (180).
use super::discrete::Discrete;
use crate::{CartBase, RomInfo};

pub(super) fn new(info: &RomInfo) -> Discrete {
    let name = match info.mapper {
        94 => "UN1ROM",
        180 => "UNROM-180",
        _ => "UxROM",
    };
    let mut cart = Discrete::new(info, name, write);
    cart.base.set_prg_16k(0, 0);
    cart.base
        .set_prg_16k(1, if info.mapper == 180 { 0 } else { -1 });
    cart
}

fn write(base: &mut CartBase, addr: u16, value: u8) {
    if addr < 0x8000 {
        return;
    }
    let data = if base.mapper_id != 2 || base.submapper == 2 {
        base.bus_conflict(addr, value)
    } else {
        value
    };
    match base.mapper_id {
        94 => base.set_prg_16k(0, ((data >> 2) & 7) as isize),
        180 => base.set_prg_16k(1, (data & 7) as isize),
        _ => base.set_prg_16k(0, data as isize),
    }
}
