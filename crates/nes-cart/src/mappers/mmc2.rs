//! MMC2 (PxROM, 9) and MMC4 (FxROM, 10).
use super::hv_mirroring;
use crate::{CartBase, Mapper, RomInfo};

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct LatchBoard {
    base: CartBase,
    mmc4: bool,
    // First index is the pattern table, second is the latch (FD or FE).
    banks: [[u8; 2]; 2],
    latch: [usize; 2],
}

impl LatchBoard {
    fn restore(&mut self, _live: &Self) -> Result<(), String> {
        if self.latch.iter().any(|&latch| latch > 1) {
            return Err("Invalid MMC2 latch".into());
        }
        Ok(())
    }

    pub(super) fn new(info: &RomInfo) -> Self {
        let mut base = CartBase::new(info);
        let mmc4 = info.mapper == 10;
        if mmc4 {
            base.set_prg_16k(1, -1);
            base.prg_ram.resize(0x2000, 0);
        } else {
            for (slot, bank) in [(1, -3), (2, -2), (3, -1)] {
                base.set_prg_8k(slot, bank);
            }
            base.prg_ram_enabled = false;
        }
        base.set_chr_4k(0, 0);
        base.set_chr_4k(1, 0);
        Self {
            base,
            mmc4,
            banks: [[0; 2]; 2],
            latch: [1; 2],
        }
    }
}

impl Mapper for LatchBoard {
    crate::mapper::impl_mapper_state!(restore);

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
        if self.mmc4 {
            "MMC4"
        } else {
            "MMC2"
        }
    }

    fn cpu_write(&mut self, addr: u16, value: u8) {
        match addr {
            0x6000..=0x7fff => self.base.write_prg_ram(addr, value),
            0xa000..=0xafff => {
                let bank = (value & 15) as isize;
                if self.mmc4 {
                    self.base.set_prg_16k(0, bank);
                } else {
                    self.base.set_prg_8k(0, bank);
                }
            }
            0xb000..=0xefff => {
                let reg = (addr as usize >> 12) - 0xb;
                let table = reg / 2;
                self.banks[table][reg & 1] = value & 31;
                if self.latch[table] == reg & 1 {
                    self.base.set_chr_4k(table, (value & 31) as isize);
                }
            }
            0xf000..=0xffff => self.base.set_mirroring(hv_mirroring(value)),
            _ => {}
        }
    }

    fn ppu_read(&mut self, addr: u16) -> u8 {
        let data = self.base.ppu_read(addr);
        let (table, latch) = match addr {
            0x0fd8 => (0, 0),
            0x0fe8 => (0, 1),
            0x0fd9..=0x0fdf if self.mmc4 => (0, 0),
            0x0fe9..=0x0fef if self.mmc4 => (0, 1),
            0x1fd8..=0x1fdf => (1, 0),
            0x1fe8..=0x1fef => (1, 1),
            _ => return data,
        };
        self.latch[table] = latch;
        self.base
            .set_chr_4k(table, self.banks[table][latch] as isize);
        data
    }
}

#[test]
fn restore_rejects_invalid_mmc2_latch() {
    let mut m = LatchBoard::new(&super::tests::info(9, 0, 2, 1));
    crate::mapper::rejects(&mut m, |s| s.latch[1] = 2);
}
