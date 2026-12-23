use super::hv_mirroring;
use crate::{CartBase, Mapper, Mirroring, RomInfo};
#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Vrc13 {
    base: CartBase,
    chr: [u8; 2],
    latch: u16,
    counter: u16,
    control: u8,
    pending: bool,
}
impl Vrc13 {
    pub fn new(i: &RomInfo) -> Self {
        let mut base = CartBase::new(i);
        base.set_prg_8k(3, -1);
        if i.mapper == 73 {
            base.set_prg_16k(1, -1);
        } else {
            base.prg_ram_enabled = false;
        }
        Self {
            base,
            chr: [0; 2],
            latch: 0,
            counter: 0,
            control: 0,
            pending: false,
        }
    }
}
impl Mapper for Vrc13 {
    crate::mapper::impl_mapper_state!();

    fn base(&self) -> &CartBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut CartBase {
        &mut self.base
    }
    fn hooks(&self) -> crate::Hooks {
        crate::Hooks { ppu_bus_address: false, audio: false, ppu: crate::PpuSync::Loose, ..crate::Hooks::ALL }
    }
    fn name(&self) -> &'static str {
        if self.base.mapper_id == 75 {
            "VRC1"
        } else {
            "VRC3"
        }
    }
    fn cpu_write(&mut self, a: u16, v: u8) {
        let page = a >> 12;
        if self.base.mapper_id == 75 {
            match page {
                8 | 10 | 12 => self
                    .base
                    .set_prg_8k(((page - 8) / 2) as usize, (v & 15) as isize),
                9 => {
                    if self.base.header_mirroring != Mirroring::FourScreen {
                        self.base.set_mirroring(hv_mirroring(v));
                    }
                    for i in 0..2 {
                        self.chr[i] = (self.chr[i] & 15) | ((v << (3 - i)) & 16);
                        self.base.set_chr_4k(i, self.chr[i] as isize);
                    }
                }
                14 | 15 => {
                    let i = (page & 1) as usize;
                    self.chr[i] = (self.chr[i] & 16) | (v & 15);
                    self.base.set_chr_4k(i, self.chr[i] as isize);
                }
                _ => {}
            }
        } else {
            match page {
                6 | 7 => self.base.write_prg_ram(a, v),
                8..=11 => {
                    let shift = (page - 8) * 4;
                    self.latch = (self.latch & !(15 << shift)) | (u16::from(v & 15) << shift);
                }
                12 => {
                    self.control = v;
                    self.pending = false;
                    if v & 2 != 0 {
                        self.counter = self.latch;
                    }
                }
                13 => {
                    self.control = (self.control & !2) | ((self.control & 1) << 1);
                    self.pending = false;
                }
                15 => self.base.set_prg_16k(0, (v & 7) as isize),
                _ => {}
            }
        }
    }
    fn cpu_clock(&mut self) {
        if self.control & 2 == 0 {
            return;
        }
        let mask = if self.control & 4 != 0 { 255 } else { 65535 };
        if self.counter & mask == mask {
            self.counter = (self.counter & !mask) | (self.latch & mask);
            self.pending = true;
        } else {
            self.counter += 1;
        }
    }
    fn irq(&self) -> bool {
        self.pending
    }
    fn reset(&mut self, _: bool) {
        self.control = 0;
        self.pending = false;
    }
}
