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
            // No Famicom board with a VRC1 has RAM. A NES 2.0 header may add it.
            base.prg_ram_enabled = i.nes2 && i.total_prg_ram() != 0;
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
impl Vrc13 {
    /// The chip has four PRG address lines, which is all a 128 KiB game needs.
    /// The English "Ninja Skill Book" is a VRC1 image of 256 KiB, made for an
    /// emulator that keeps the whole value.
    fn vrc1_prg_bank(&self, value: u8) -> isize {
        let mask = if self.base.prg_rom.len() > 0x20000 { 0xFF } else { 0x0F };
        (value & mask).into()
    }

    fn keep_ram(&mut self, live: &mut Self) -> Result<(), String> {
        self.base.prg_ram_enabled = live.base.prg_ram_enabled;
        Ok(())
    }
}
impl Mapper for Vrc13 {
    crate::mapper::impl_mapper_state!(keep_ram);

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
                6 | 7 => self.base.write_prg_ram(a, v),
                8 | 10 | 12 => self.base.set_prg_8k(((page - 8) / 2) as usize, self.vrc1_prg_bank(v)),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn vrc1(prg_16k: u8, nvram: bool) -> Vrc13 {
        let mut info = super::super::tests::info(75, 0, prg_16k, 16);
        if nvram {
            (info.battery, info.prg_nvram_size) = (true, 0x2000);
        }
        Vrc13::new(&info)
    }

    #[test]
    fn prg_registers_have_four_bits_unless_the_image_needs_more() {
        for (prg_16k, bank) in [(8, 0x0D), (16, 0x1D)] {
            let mut m = vrc1(prg_16k, false);
            for (addr, window) in [(0x8000, 0x8000), (0xA000, 0xA000), (0xC000, 0xC000)] {
                m.cpu_write(addr, 0x1D);
                assert_eq!(m.cpu_read(window, 0), bank);
            }
            assert_eq!(m.cpu_read(0xE000, 0), prg_16k * 2 - 1);
        }
    }

    #[test]
    fn ram_exists_only_if_the_header_says_so() {
        let mut bare = vrc1(16, false);
        bare.cpu_write(0x6123, 0x5A);
        assert_eq!(bare.cpu_read(0x6123, 0xAD), 0xAD);
        let mut m = vrc1(16, true);
        m.cpu_write(0x7FFF, 0x5A);
        assert_eq!(m.cpu_read(0x7FFF, 0xAD), 0x5A);
        assert_eq!(m.battery_ram().unwrap()[0x1FFF], 0x5A);
        // A state of an earlier version has the RAM switched off.
        m.base.prg_ram_enabled = false;
        let old = m.save_state();
        let mut live = vrc1(16, true);
        live.load_state(&old).unwrap();
        assert_eq!(live.cpu_read(0x7FFF, 0xAD), 0x5A);
    }
}
