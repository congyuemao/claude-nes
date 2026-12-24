//! Data-latch boards whose ROM bank selects are wired directly to CPU data.
use super::{discrete::Discrete, hv_mirroring, single_screen};
use crate::{CartBase, Mirroring, RomInfo};
pub(super) fn new(i: &RomInfo) -> Discrete {
    let name = match i.mapper {
        38 => "Bit Corp. PCI-556",
        70 | 152 => "Bandai 74161/7432",
        78 => "Jaleco JF-16",
        89 => "Sunsoft-2",
        97 => "Irem TAM-S1",
        101 => "Jaleco JF-10",
        107 => "Magic Dragon",
        113 => "HES NTD-8",
        133 => "Sachen SA-016-1M",
        145 => "Sachen SA-72007",
        148 => "Sachen SA-008-A",
        149 => "Sachen SA-0036",
        177 => "Henggedianzi",
        179 => "Henggedianzi",
        184 => "Sunsoft-1",
        240 => "C&E",
        _ => unreachable!(),
    };
    let mut m = Discrete::new(i, name, if i.mapper == 70 && !i.nes2 && i.prg_rom.len() <= 0x20000 { write_70_or_152 } else { write });
    if matches!(i.mapper, 70 | 78 | 89 | 152) || (i.mapper == 184 && m.base.chr_is_ram) {
        m.base.set_prg_16k(1, -1);
    }
    if i.mapper == 97 {
        m.base.set_prg_16k(0, -1);
        m.base.set_prg_16k(1, 0);
    }
    if i.mapper == 152 {
        m.base.set_mirroring(single_screen(false));
    }
    if i.mapper == 184 && !m.base.chr_is_ram {
        m.base.set_chr_4k(1, 4);
    }
    if matches!(i.mapper, 38 | 101 | 184) {
        m.base.prg_ram_enabled = false;
    }
    m
}
/// Mapper 152 was split from 70 after iNES, so old headers of its games (Arkanoid II, Saint
/// Seiya, ...) still say 70: the same latch, but bit 7 selects the nametable page instead of
/// solder pads. On a hardwired board that bit has nothing to select, since none has more
/// than 128 KiB of PRG ROM (an enlarged translation has, and keeps its header). So the first write that sets it tells the board, and from then
/// on it is one-screen, which save states keep as the mirroring.
/// https://www.nesdev.org/wiki/INES_Mapper_152
fn write_70_or_152(b: &mut CartBase, a: u16, v: u8) {
    let page = (a >= 0x8000).then(|| b.bus_conflict(a, v) & 0x80 != 0);
    write(b, a, v);
    let one_screen = matches!(b.mirroring, Mirroring::SingleScreenA | Mirroring::SingleScreenB);
    if let Some(upper) = page.filter(|&upper| upper || one_screen) {
        b.set_mirroring(single_screen(upper));
    }
}

fn write(b: &mut CartBase, a: u16, v: u8) {
    let rom = a >= 0x8000;
    let mid = (0x6000..0x8000).contains(&a);
    let expansion = a & 0xe100 == 0x4100;
    let v = if rom && matches!(b.mapper_id, 70 | 78 | 89 | 148 | 152) {
        b.bus_conflict(a, v)
    } else {
        v
    };
    match b.mapper_id {
        38 if a & 0x7000 == 0x7000 => {
            b.set_prg_32k((v & 3) as isize);
            b.set_chr_8k(((v >> 2) & 3) as isize);
        }
        70 | 152 if rom => {
            b.set_prg_16k(
                0,
                ((v >> 4) & if b.mapper_id == 152 { 7 } else { 15 }) as isize,
            );
            b.set_chr_8k((v & 15) as isize);
            if b.mapper_id == 152 {
                b.set_mirroring(single_screen(v & 128 != 0));
            }
        }
        78 if rom => {
            b.set_prg_16k(0, (v & 7) as isize);
            b.set_chr_8k((v >> 4) as isize);
            b.set_mirroring(if b.submapper == 3 {
                hv_mirroring((v >> 3) ^ 1)
            } else {
                single_screen(v & 8 != 0)
            });
        }
        89 if rom => {
            b.set_prg_16k(0, ((v >> 4) & 7) as isize);
            b.set_chr_8k(((v & 7) | ((v >> 4) & 8)) as isize);
            b.set_mirroring(single_screen(v & 8 != 0));
        }
        97 if (0x8000..0xc000).contains(&a) => {
            b.set_prg_16k(1, (v & 31) as isize);
            b.set_mirroring(hv_mirroring((v >> 7) ^ 1));
        }
        101 if mid => b.set_chr_8k(v as isize),
        107 if rom => {
            b.set_prg_32k((v >> 1) as isize);
            b.set_chr_8k(v as isize);
        }
        113 if expansion => {
            b.set_prg_32k(((v >> 3) & 7) as isize);
            b.set_chr_8k(((v & 7) | ((v >> 3) & 8)) as isize);
            b.set_mirroring(hv_mirroring((v >> 7) ^ 1));
        }
        133 if expansion => {
            b.set_prg_32k(((v >> 2) & 1) as isize);
            b.set_chr_8k((v & 3) as isize);
        }
        145 if expansion => b.set_chr_8k((v >> 7) as isize),
        148 if rom => {
            b.set_prg_32k(((v >> 3) & 1) as isize);
            b.set_chr_8k((v & 7) as isize);
        }
        149 if rom => b.set_chr_8k((v >> 7) as isize),
        177 if rom => {
            b.set_prg_32k((v & 31) as isize);
            b.set_mirroring(hv_mirroring(v >> 5));
        }
        179 if a >> 12 == 5 => b.set_prg_32k((v >> 1) as isize),
        179 if rom => b.set_mirroring(hv_mirroring(v)),
        184 if mid && b.chr_is_ram => b.set_prg_16k(0, (v & 7) as isize),
        184 if mid => {
            b.set_chr_4k(0, (v & 7) as isize);
            b.set_chr_4k(1, (((v >> 4) & 3) | 4) as isize);
        }
        240 if (0x4020..0x6000).contains(&a) => {
            b.set_prg_32k((v >> 4) as isize);
            b.set_chr_8k((v & 15) as isize);
        }
        _ => {}
    }
}
