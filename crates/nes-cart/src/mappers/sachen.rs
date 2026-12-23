use crate::{CartBase, Mapper, Mirroring, NtSource, RomInfo};

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Sachen {
    base: CartBase,
    regs: [u8; 8],
    index: usize,
    acc: u8,
    stage: u8,
    invert: bool,
    increment: bool,
}
impl Sachen {
    fn restore(&mut self, _live: &Self) -> Result<(), String> {
        if self.index >= self.regs.len() {
            return Err("Invalid Sachen register index".into());
        }
        Ok(())
    }

    pub fn new(i: &RomInfo) -> Self {
        let mut base = CartBase::new(i);
        base.prg_ram_enabled = false;
        let mut m = Self {
            base,
            regs: [0; 8],
            index: 0,
            acc: 0,
            stage: 0,
            invert: true,
            increment: false,
        };
        if i.mapper != 147 {
            m.sync();
        }
        m
    }
    fn sync(&mut self) {
        let r = &self.regs;
        if self.base.mapper_id == 141 {
            let simple = r[7] & 1 != 0;
            if !self.base.chr_is_ram {
                for slot in 0..4 {
                    let reg = r[if simple { 0 } else { slot }];
                    // PPU A11 bypasses the 8259A and feeds CHR A11 directly.
                    let bank = (r[4] << 4) | (reg << 1) | (slot as u8 & 1);
                    self.base.set_chr_2k(slot, bank as isize);
                }
            }
            self.base.set_prg_32k(r[5] as isize);
            match if simple { 0 } else { r[7] >> 1 } {
                0 => self.base.set_mirroring(Mirroring::Vertical),
                1 => self.base.set_mirroring(Mirroring::Horizontal),
                2 => {
                    for slot in 0..4 {
                        self.base
                            .set_nametable(slot, NtSource::Ciram(u8::from(slot != 0)));
                    }
                }
                _ => self.base.set_mirroring(Mirroring::SingleScreenA),
            }
            return;
        }
        let chr = if self.base.mapper_id == 150 {
            ((r[4] & 1) << 2) | (r[6] & 3)
        } else {
            (r[2] & 1) | ((r[4] & 1) << 1) | ((r[6] & 3) << 2)
        };
        self.base.set_chr_8k(chr as isize);
        self.base.set_prg_32k((r[5] & 3) as isize);
        match r[7] >> 1 {
            0 => {
                for i in 0..4 {
                    self.base
                        .set_nametable(i, NtSource::Ciram(u8::from(i == 3)));
                }
            }
            1 => self.base.set_mirroring(Mirroring::Horizontal),
            2 => self.base.set_mirroring(Mirroring::Vertical),
            _ => self.base.set_mirroring(Mirroring::SingleScreenB),
        }
    }
    fn read(&self, a: u16, b: u8) -> u8 {
        if self.base.mapper_id == 147 && a & 0xe103 == 0x4100 {
            let upper = (self.stage ^ if self.invert { 255 } else { 0 }) & 0xf0;
            return (upper | self.acc & 15).rotate_left(2);
        }
        if matches!(self.base.mapper_id, 150 | 243) && a & 0xc101 == 0x4101 {
            return (b & !7) | self.regs[self.index];
        }
        self.base.cpu_read(a, b)
    }
}
impl Mapper for Sachen {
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
        match self.base.mapper_id {
            141 => "Sachen 8259A",
            147 => "Sachen TCU-01 / JV001",
            _ => "Sachen 74LS374N",
        }
    }
    fn cpu_read(&mut self, a: u16, b: u8) -> u8 {
        self.read(a, b)
    }
    fn cpu_peek(&self, a: u16) -> u8 {
        self.read(a, 0)
    }
    fn cpu_write(&mut self, a: u16, v: u8) {
        if self.base.mapper_id != 147 {
            match a & 0xc101 {
                0x4100 => self.index = (v & 7) as usize,
                0x4101 => {
                    self.regs[self.index] = v & 7;
                    self.sync();
                }
                _ => {}
            }
            return;
        }
        if a >= 0x8000 {
            let out = (self.stage & 0xf0) | (self.acc & 15);
            self.base
                .set_prg_32k((((out >> 4) & 2) | (out & 1)) as isize);
            self.base.set_chr_8k(((out >> 1) & 15) as isize);
        } else {
            let v = v.rotate_right(2);
            match a & 0xe103 {
                0x4100 => {
                    self.acc = if self.increment {
                        self.acc.wrapping_add(1)
                    } else {
                        (self.stage & 15) ^ if self.invert { 15 } else { 0 }
                    }
                }
                0x4101 => self.invert = v & 1 != 0,
                0x4102 => self.stage = v,
                0x4103 => self.increment = v & 1 != 0,
                _ => {}
            }
        }
    }
}

#[test]
fn restore_rejects_invalid_register_index() {
    use crate::mapper::rejects;
    let mut m = Sachen::new(&super::tests::info(150, 0, 2, 1));
    rejects(&mut m, |s| s.index = 8);
}
