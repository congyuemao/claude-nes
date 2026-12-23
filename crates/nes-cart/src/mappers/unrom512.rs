//! UNROM 512 (30). Flash command writes are ignored. The bank latch remains active.
use super::single_screen;
use crate::{CartBase, Mapper, Mirroring, NtSource, RomInfo};

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Unrom512 {
    base: CartBase,
    conflicts: bool,
    single: bool,
    four: bool,
}

impl Unrom512 {
    pub(super) fn new(info: &RomInfo, four: bool) -> Self {
        let mut base = CartBase::new(info);
        base.prg_ram.clear(); // The battery flag describes self-flashable PRG.
        base.prg_ram_enabled = false;
        let ram_size = if info.nes2 {
            info.total_chr_ram().max(0x2000)
        } else {
            0x8000
        };
        if !base.chr_is_ram {
            base.chr.clear();
            base.chr_is_ram = true;
        }
        base.chr.resize(ram_size, 0);
        base.set_prg_16k(1, -1);
        let four = four && info.submapper != 3;
        let single = !four
            && info.submapper != 3
            && matches!(
                info.mirroring,
                Mirroring::FourScreen | Mirroring::SingleScreenA | Mirroring::SingleScreenB
            );
        if four {
            // The final 8 KiB of CHR RAM backs both nametables and scratch RAM.
            let first = (base.chr_banks_1k() - 8) as u32;
            for i in 0..4 {
                base.set_nametable(i, NtSource::Chr(first + i as u32));
            }
        } else if single {
            base.set_mirroring(single_screen(false));
        } else if info.submapper == 3 {
            base.set_mirroring(Mirroring::Horizontal);
        }
        let conflicts = info.submapper == 2 || (info.submapper == 0 && !info.battery);
        Self {
            base,
            conflicts,
            single,
            four,
        }
    }

    fn scratch_offset(&self, addr: u16) -> Option<usize> {
        if self.four && (0x3000..0x3f00).contains(&addr) {
            Some(self.base.chr.len() - 0x1000 + (addr as usize & 0xfff))
        } else {
            None
        }
    }
}

impl Mapper for Unrom512 {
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
        "UNROM 512"
    }

    fn cpu_write(&mut self, addr: u16, value: u8) {
        if addr < 0x8000 || (!self.conflicts && addr < 0xc000) {
            return;
        }
        let data = if self.conflicts {
            self.base.bus_conflict(addr, value)
        } else {
            value
        };
        self.base.set_prg_16k(0, (data & 31) as isize);
        self.base.set_chr_8k(((data >> 5) & 3) as isize);
        if self.single {
            self.base.set_mirroring(single_screen(data & 0x80 != 0));
        } else if self.base.submapper == 3 {
            self.base.set_mirroring(if data & 0x80 == 0 {
                Mirroring::Horizontal
            } else {
                Mirroring::Vertical
            });
        }
    }

    fn ppu_peek(&self, addr: u16) -> u8 {
        if let Some(i) = self.scratch_offset(addr) {
            self.base.chr[i]
        } else {
            self.base.ppu_read(addr)
        }
    }
    fn ppu_read(&mut self, addr: u16) -> u8 {
        self.ppu_peek(addr)
    }
    fn ppu_write(&mut self, addr: u16, value: u8) {
        if let Some(i) = self.scratch_offset(addr) {
            self.base.chr[i] = value;
        } else {
            self.base.ppu_write(addr, value);
        }
    }
}
