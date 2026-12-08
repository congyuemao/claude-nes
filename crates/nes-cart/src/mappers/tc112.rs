//! NTDEC TC-112. Low three address bits select a register throughout $6000-$7FFF.
use super::{discrete::Discrete, hv_mirroring};
use crate::{CartBase, Mirroring, RomInfo};

fn write_banks(base: &mut CartBase, addr: u16, value: u8) {
    match addr & 0xe007 {
        0x6000 => base.set_chr_4k(0, (value >> 2) as isize),
        0x6001 => base.set_chr_2k(2, (value >> 1) as isize),
        0x6002 => base.set_chr_2k(3, (value >> 1) as isize),
        0x6003 => base.set_prg_8k(0, (value & 31) as isize),
        _ => {}
    }
}

pub(super) fn new(info: &RomInfo) -> Discrete {
    // War in the Gulf's H2527 PCB straps CIRAM A10 to PPU A10 (NesCartDB).
    // Fighting Hero connects CIRAM to the TC-112's mirroring output instead.
    let mut cart = if info.crc32 == 0x638d_bc52 {
        let mut cart = Discrete::new(info, "NTDEC TC-112", write_banks);
        cart.base.set_mirroring(Mirroring::Vertical);
        cart
    } else {
        Discrete::new(info, "NTDEC TC-112", |base, addr, value| {
            if addr & 0xe007 == 0x6004 {
                base.set_mirroring(hv_mirroring(value));
            } else {
                write_banks(base, addr, value);
            }
        })
    };
    cart.base.prg_ram_enabled = false;
    for slot in 1..4 {
        cart.base.set_prg_8k(slot, slot as isize - 4);
    }
    cart.base.set_chr_2k(2, 0);
    cart.base.set_chr_2k(3, 0);
    cart
}
