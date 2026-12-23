//! C&E Feng Shen Bang. The last ROM window has a special A17 decode.
use crate::{CartBase, Mapper, RomInfo};
#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Cne {
    base: CartBase,
    last: u8,
}
impl Cne {
    pub fn new(i: &RomInfo) -> Self {
        let mut base = CartBase::new(i);
        base.prg_ram.resize(2048, 0);
        base.set_prg_16k(1, -1);
        Self { base, last: 255 }
    }
    fn read(&self, a: u16, b: u8) -> u8 {
        match a {
            0x6800..=0x6fff => self.base.prg_ram[a as usize & 2047],
            0x8000..=0xffff if a & 0xffe4 == 0xffe4 => {
                self.base.prg_rom[((usize::from(self.last | 16) * 8192) + (a as usize & 8191))
                    % self.base.prg_rom.len()]
            }
            0x8000..=0xffff => self.base.read_prg(a),
            _ => b,
        }
    }
}
impl Mapper for Cne {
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
        "C&E Feng Shen Bang"
    }
    fn cpu_read(&mut self, a: u16, b: u8) -> u8 {
        self.read(a, b)
    }
    fn cpu_peek(&self, a: u16) -> u8 {
        self.read(a, 0)
    }
    fn cpu_write(&mut self, a: u16, v: u8) {
        match a {
            0x6000..=0x67ff if a & 4 != 0 => self.base.set_chr_2k((a & 3) as usize, v as isize),
            0x6000..=0x67ff => {
                if a & 3 == 3 {
                    self.last = v;
                }
                self.base.set_prg_8k((a & 3) as usize, v as isize);
            }
            0x6800..=0x6fff => self.base.prg_ram[a as usize & 2047] = v,
            _ => {}
        }
    }
}
