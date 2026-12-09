//! GxROM (66) and the Jaleco JF-11/JF-14 (140) with its latch in RAM space.
use super::discrete::Discrete;
use crate::{CartBase, RomInfo};

pub(super) fn new(info: &RomInfo) -> Discrete {
    if info.mapper == 140 {
        let mut cart = Discrete::new(info, "Jaleco JF-11/14", |base, addr, data| {
            if (0x6000..0x8000).contains(&addr) {
                banks(base, data);
            }
        });
        cart.base.prg_ram_enabled = false;
        cart
    } else if info.nes2 {
        Discrete::new(info, "GxROM", |base, addr, value| {
            if addr >= 0x8000 {
                banks(base, base.bus_conflict(addr, value));
            }
        })
    } else {
        // iNES 1.0 images skip the bus conflict, as FCEUX does: translations made
        // on such emulators write bank numbers that the ROM byte would mask.
        // Licensed games avoid conflicts, so they behave the same either way.
        // The same latch also answers at $6000-$7FFF when no RAM is mapped there:
        // Jaleco's JF-11/JF-14 (mapper 140) is GNROM with the port moved to
        // $6000-$7FFF, and some of its games carry mapper 66 headers (Youkai Club,
        // Mississippi Satsujin Jiken PRG1). A real GxROM decodes nothing there, so
        // its games never write that range.
        Discrete::new(info, "GxROM", |base, addr, value| {
            if addr >= 0x8000 || (addr >= 0x6000 && !base.prg_ram_enabled) {
                banks(base, value);
            }
        })
    }
}

fn banks(base: &mut CartBase, data: u8) {
    base.set_prg_32k((data >> 4) as isize);
    base.set_chr_8k((data & 15) as isize);
}
