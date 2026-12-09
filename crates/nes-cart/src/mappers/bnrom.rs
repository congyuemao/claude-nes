//! Mapper 34 multiplexes two unrelated boards based on the header.
use super::discrete::Discrete;
use crate::RomInfo;

pub(super) fn new(info: &RomInfo) -> Discrete {
    if info.submapper == 1 || (info.submapper == 0 && info.chr_rom.len() > 0x2000) {
        let mut cart = Discrete::new(info, "NINA-001", |base, addr, value| {
            // The RAM also receives the full byte, including at these three addresses.
            match addr {
                0x7ffd => base.set_prg_32k((value & 1) as isize),
                0x7ffe => base.set_chr_4k(0, (value & 15) as isize),
                0x7fff => base.set_chr_4k(1, (value & 15) as isize),
                _ => {}
            }
        });
        cart.base.prg_ram.resize(0x2000, 0);
        cart.base.prg_ram_enabled = true;
        cart
    } else if info.nes2 {
        Discrete::new(info, "BNROM", |base, addr, value| {
            if addr >= 0x8000 {
                base.set_prg_32k(base.bus_conflict(addr, value) as isize);
            }
        })
    } else {
        // iNES 1.0 images skip the bus conflict, as FCEUX does. Oversized Chinese
        // releases (1 MiB) write bank numbers over code that would mask them.
        Discrete::new(info, "BNROM", |base, addr, value| {
            if addr >= 0x8000 {
                base.set_prg_32k(value as isize);
            }
        })
    }
}
