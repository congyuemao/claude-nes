//! CNROM (3) and the CHR chip-select protection variant (185).
use super::discrete::Discrete;
use crate::{CartBase, Mapper, RomInfo};

pub(super) fn new(info: &RomInfo) -> Discrete {
    Discrete::new(info, "CNROM", |base, addr, value| {
        if addr >= 0x8000 {
            let data = if base.submapper == 2 {
                base.bus_conflict(addr, value)
            } else {
                value
            };
            base.set_chr_8k(data as isize);
        }
    })
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Protected {
    base: CartBase,
    chip_select: Option<u8>,
    latch: u8,
    startup_reads: u8,
}

impl Protected {
    pub(super) fn new(info: &RomInfo) -> Self {
        // Known PRG+CHR checksums from Mesen2's UI/Dependencies/MesenNesDB.txt.
        // https://github.com/SourMesen/Mesen2/blob/master/UI/Dependencies/MesenNesDB.txt
        // Seicross, for example, probes a whole tile instead of a single byte.
        let chip_select = match info.submapper {
            4..=7 => Some(info.submapper & 3),
            _ => match info.crc32 {
                0x0f05_ff0a => Some(0),
                0x9c52_1240 | 0xcf0c_9d97 | 0xd40f_a953 => Some(1),
                0x5c2e_138e | 0x7ce2_b173 | 0x87d7_caf0 | 0x87da_4bd0 | 0x892c_bbc2
                | 0x8e62_d229 | 0xd4e1_e59e => Some(2),
                0x74f0_a89f | 0xa310_f18c | 0xa8a9_b982 => Some(3),
                _ => None,
            },
        };
        let mut base = CartBase::new(info);
        base.prg_ram_enabled = false;
        Self {
            base,
            chip_select,
            latch: 0,
            startup_reads: 2,
        }
    }
}

impl Mapper for Protected {
    crate::mapper::impl_mapper_state!();

    fn base(&self) -> &CartBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut CartBase {
        &mut self.base
    }
    fn hooks(&self) -> crate::Hooks {
        crate::Hooks::NONE
    }
    fn name(&self) -> &'static str {
        "CNROM (185)"
    }

    fn cpu_write(&mut self, addr: u16, value: u8) {
        if addr >= 0x8000 {
            self.latch = self.base.bus_conflict(addr, value) & 3;
        }
    }

    fn ppu_peek(&self, addr: u16) -> u8 {
        let enabled = self
            .chip_select
            .map_or(self.startup_reads == 0, |key| self.latch == key);
        if addr < 0x2000 && !enabled {
            0xff
        } else {
            self.base.ppu_read(addr)
        }
    }

    fn ppu_read(&mut self, addr: u16) -> u8 {
        let value = self.ppu_peek(addr);
        // The Mapper interface sees pattern reads, without a separate $2007
        // strobe. Unknown dumps use the two-read startup probe heuristic.
        if addr < 0x2000 && self.startup_reads > 0 {
            self.startup_reads -= 1;
        }
        value
    }

    fn reset(&mut self, soft: bool) {
        self.startup_reads = 2;
        if !soft {
            self.latch = 0;
        }
    }
}
