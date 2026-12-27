use super::vrc::mirroring;
use crate::{CartBase, Mapper, NtSource, RomInfo};
#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Sunsoft {
    base: CartBase,
    nt: [u8; 2],
    mode: u8,
    count: u16,
    low: bool,
    enabled: bool,
    pending: bool,
    license: u32,
    external: bool,
}
impl Sunsoft {
    pub fn new(i: &RomInfo) -> Self {
        let mut base = CartBase::new(i);
        base.set_prg_16k(1, -1);
        // Sunsoft-4 boards hold at most 256 KiB of internal ROM in a single
        // power-of-two chip. A 144 KiB iNES 1.0 image can only be Nantettatte!!
        // Baseball's 128 KiB base cartridge followed by a 16 KiB sub-cartridge
        // (NES 2.0 submapper 1). Treated as plain Sunsoft-4, its last 16 KiB
        // (sub-cartridge data) would be mapped as the fixed bank at $C000.
        if i.mapper == 68 && !i.nes2 && i.submapper == 0 && i.prg_rom.len() == 0x24000 {
            base.submapper = 1;
        }
        if i.mapper == 68 && base.submapper == 1 {
            base.set_prg_16k(1, 7);
        }
        base.prg_ram_enabled = false;
        Self {
            base,
            nt: [128; 2],
            mode: 0,
            count: 0,
            low: false,
            enabled: false,
            pending: false,
            license: 0,
            external: false,
        }
    }
    fn sync_nt(&mut self) {
        self.base.set_mirroring(mirroring(self.mode));
        // An arcade cabinet has all four nametables itself.
        if self.mode & 16 != 0 && !self.base.in_cabinet {
            for i in 0..4 {
                if let NtSource::Ciram(p) = self.base.nt_map[i] {
                    self.base
                        .set_nametable(i, NtSource::Chr(self.nt[p as usize] as u32));
                }
            }
        }
    }
    fn read(&self, a: u16, b: u8) -> u8 {
        if self.external
            && (0x8000..0xc000).contains(&a)
            && (self.license == 0 || self.base.prg_banks_16k() <= 8)
        {
            b
        } else {
            self.base.cpu_read(a, b)
        }
    }
}
impl Mapper for Sunsoft {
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
        if self.base.mapper_id == 67 {
            "Sunsoft-3"
        } else {
            "Sunsoft-4"
        }
    }
    fn cpu_read(&mut self, a: u16, b: u8) -> u8 {
        self.read(a, b)
    }
    fn cpu_peek(&self, a: u16) -> u8 {
        self.read(a, 0)
    }
    fn cpu_write(&mut self, a: u16, v: u8) {
        if a < 0x8000 {
            if a >= 0x6000 {
                if self.base.mapper_id == 68
                    && self.base.submapper == 1
                    && !self.base.prg_ram_enabled
                {
                    self.license = 107520;
                }
                self.base.write_prg_ram(a, v);
            }
            return;
        }
        let page = a >> 12;
        if self.base.mapper_id == 67 {
            if a & 0x800 == 0 {
                self.pending = false;
                return;
            }
            match page {
                8..=11 => self.base.set_chr_2k((page - 8) as usize, v as isize),
                12 => {
                    if self.low {
                        self.count = (self.count & 0xff00) | u16::from(v);
                    } else {
                        self.count = (self.count & 255) | (u16::from(v) << 8);
                    }
                    self.low = !self.low;
                }
                13 => {
                    self.enabled = v & 16 != 0;
                    self.low = false;
                }
                14 => self.base.set_mirroring(mirroring(v)),
                _ => self.base.set_prg_16k(0, (v & 15) as isize),
            }
        } else {
            match page {
                8..=11 => self.base.set_chr_2k((page - 8) as usize, v as isize),
                12 | 13 => {
                    self.nt[(page & 1) as usize] = v | 128;
                    self.sync_nt();
                }
                14 => {
                    self.mode = v;
                    self.sync_nt();
                }
                _ => {
                    self.base.prg_ram_enabled = v & 16 != 0;
                    self.external = self.base.submapper == 1 && v & 8 == 0;
                    let bank = if self.external {
                        8 + usize::from(v & 7) % self.base.prg_banks_16k().saturating_sub(8).max(1)
                    } else if self.base.submapper == 1 {
                        usize::from(v & 7)
                    } else {
                        usize::from(v & 15)
                    };
                    self.base.set_prg_16k(0, bank as isize);
                }
            }
        }
    }
    fn cpu_clock(&mut self) {
        self.license = self.license.saturating_sub(1);
        if self.enabled {
            self.count = self.count.wrapping_sub(1);
            if self.count == 65535 {
                self.pending = true;
                self.enabled = false;
            }
        }
    }
    fn irq(&self) -> bool {
        self.pending
    }
    fn reset(&mut self, _: bool) {
        self.enabled = false;
        self.pending = false;
        self.low = false;
    }
}
