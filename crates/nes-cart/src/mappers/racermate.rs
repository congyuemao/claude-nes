//! RacerMate Challenge II. The shipped boards use D2 to clear the counter.
use crate::{CartBase, Mapper, Mirroring, RomInfo};

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Racermate {
    base: CartBase,
    nvram_start: usize,
    protected: bool,
    irq_disabled: bool,
    counter: u16,
}

impl Racermate {
    fn restore(&mut self, live: &Self) -> Result<(), String> {
        if self.nvram_start != live.nvram_start {
            return Err("RacerMate battery configuration differs".into());
        }
        Ok(())
    }

    pub(super) fn new(info: &RomInfo) -> Self {
        let mut base = CartBase::new(info);
        base.chr.resize(0x10000, 0);
        base.chr_is_ram = true;
        base.prg_ram_enabled = false;
        base.set_mirroring(Mirroring::Vertical);
        base.set_prg_16k(1, -1);
        base.set_chr_4k(1, 0);
        // Stock boards back only U2. A jumper modification backs both SRAMs.
        let nvram_start = if info.chr_nvram_size >= 0x10000 {
            0
        } else {
            0x8000
        };
        Self {
            base,
            nvram_start,
            protected: true,
            irq_disabled: false,
            counter: 0,
        }
    }

    fn inaccessible(&self, addr: u16) -> bool {
        self.protected
            && addr < 0x2000
            && self.base.chr_map[usize::from(addr >> 10)] >= self.nvram_start
    }
}

impl Mapper for Racermate {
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
        "RacerMate Challenge II"
    }

    fn cpu_write(&mut self, addr: u16, value: u8) {
        match addr {
            0x8000..=0xbfff => {
                self.base.set_prg_16k(0, (value >> 6) as isize);
                self.base.set_chr_4k(1, (value & 15) as isize);
            }
            0xc000..=0xffff => {
                let disabled = value & 4 != 0;
                if disabled {
                    self.counter = 0;
                } else if self.irq_disabled {
                    self.protected = false;
                }
                self.irq_disabled = disabled;
            }
            _ => {}
        }
    }

    fn cpu_clock(&mut self) {
        if !self.irq_disabled {
            self.counter = self.counter.wrapping_add(1);
        }
    }
    fn irq(&self) -> bool {
        self.counter & 0x400 != 0
    }

    fn ppu_peek(&self, addr: u16) -> u8 {
        if self.inaccessible(addr) {
            addr as u8
        } else {
            self.base.ppu_read(addr)
        }
    }
    fn ppu_read(&mut self, addr: u16) -> u8 {
        self.ppu_peek(addr)
    }
    fn ppu_write(&mut self, addr: u16, value: u8) {
        if !self.inaccessible(addr) {
            self.base.ppu_write(addr, value);
        }
    }

    fn battery_ram(&self) -> Option<&[u8]> {
        Some(&self.base.chr[self.nvram_start..])
    }
    fn load_battery_ram(&mut self, data: &[u8]) -> crate::BatteryFit {
        crate::mapper::copy_battery(&mut self.base.chr[self.nvram_start..], data)
    }
    fn reset(&mut self, soft: bool) {
        if !soft {
            self.protected = true;
            self.irq_disabled = false;
            self.counter = 0;
            self.base.set_prg_16k(0, 0);
            self.base.set_chr_4k(1, 0);
        }
    }
}

#[test]
fn restore_rejects_invalid_battery_start() {
    use crate::mapper::rejects;
    let mut m = Racermate::new(&super::tests::info(168, 0, 2, 1));
    rejects(&mut m, |s| s.nvram_start = usize::MAX);
}
