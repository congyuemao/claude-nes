use super::hv_mirroring;
use crate::{CartBase, Mapper, Mirroring, RomInfo};
#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Irem {
    base: CartBase,
    prg: u8,
    swap: usize,
    latch: u16,
    count: u16,
    enabled: bool,
    pending: bool,
}
impl Irem {
    fn restore(&mut self, _live: &Self) -> Result<(), String> {
        if !matches!(self.swap, 0 | 2) {
            return Err("Invalid Irem PRG slot".into());
        }
        Ok(())
    }

    pub fn new(i: &RomInfo) -> Self {
        let mut base = CartBase::new(i);
        base.set_prg_16k(1, -1);
        if i.mapper == 32 && i.submapper == 1 {
            base.set_mirroring(Mirroring::SingleScreenB);
        }
        // An iNES 1.0 header cannot say whether a board without a battery has work
        // RAM. Image Fight (J) builds its background map in 8 KiB of RAM at
        // $6000-$7FFF, so iNES 1.0 G-101 images get it, as in FCEUX. The other
        // G-101 games never access that range. NES 2.0 headers give the real size.
        base.prg_ram_enabled = i.nes2 || i.battery || i.mapper == 32;
        Self {
            base,
            prg: 0,
            swap: 0,
            latch: 0,
            count: 0,
            enabled: false,
            pending: false,
        }
    }
    fn sync(&mut self) {
        self.base.set_prg_8k(self.swap, self.prg as isize);
        self.base.set_prg_8k(self.swap ^ 2, -2);
    }
}
impl Mapper for Irem {
    crate::mapper::impl_mapper_state!(restore);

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
        if self.base.mapper_id == 32 {
            "Irem G-101"
        } else {
            "Irem H3001"
        }
    }
    fn cpu_write(&mut self, a: u16, v: u8) {
        let h = self.base.mapper_id == 65;
        match a >> 12 {
            6 | 7 => self.base.write_prg_ram(a, v),
            8 => {
                self.prg = v & if h { 63 } else { 31 };
                self.sync();
            }
            9 if h => match a & 7 {
                0 => {
                    self.swap = ((v >> 6) & 2) as usize;
                    self.sync();
                }
                1 => self.base.set_mirroring(if v & 64 != 0 {
                    Mirroring::SingleScreenA
                } else {
                    hv_mirroring(v >> 7)
                }),
                3 => {
                    self.enabled = v & 128 != 0;
                    self.pending = false;
                }
                4 => {
                    self.count = self.latch;
                    self.pending = false;
                }
                5 => self.latch = (self.latch & 255) | (u16::from(v) << 8),
                6 => self.latch = (self.latch & 0xff00) | u16::from(v),
                _ => {}
            },
            9 if self.base.submapper != 1 => {
                self.swap = (v & 2) as usize;
                self.sync();
                self.base.set_mirroring(hv_mirroring(v));
            }
            10 => self
                .base
                .set_prg_8k(1, (v & if h { 63 } else { 31 }) as isize),
            11 => self.base.set_chr_1k((a & 7) as usize, v as isize),
            _ => {}
        }
    }
    fn cpu_clock(&mut self) {
        if self.enabled && self.count != 0 {
            self.count -= 1;
            if self.count == 0 {
                self.pending = true;
            }
        }
    }
    fn irq(&self) -> bool {
        self.pending
    }
    fn reset(&mut self, _: bool) {
        self.enabled = false;
        self.pending = false;
    }
}

#[test]
fn restore_rejects_invalid_irem_prg_slot() {
    let mut m = Irem::new(&super::tests::info(32, 0, 2, 1));
    crate::mapper::rejects(&mut m, |s| s.swap = 3);
}
