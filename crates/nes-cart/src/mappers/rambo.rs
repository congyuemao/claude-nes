use super::hv_mirroring;
use crate::{CartBase, Mapper, RomInfo};
pub(super) struct Rambo {
    base: CartBase,
    select: u8,
    banks: [u8; 16],
    a12_high: bool,
    low_m2: u8,
    latch: u8,
    count: u8,
    reload: bool,
    enabled: bool,
    cycle: bool,
    divide: u8,
    delay: u8,
    pending: bool,
}
impl Rambo {
    pub fn new(i: &RomInfo) -> Self {
        let mut base = CartBase::new(i);
        base.set_prg_16k(1, -1);
        base.prg_ram_enabled = false;
        let mut banks = [0; 16];
        banks[7] = 1;
        banks[15] = base.prg_banks_8k().wrapping_sub(2) as u8;
        Self {
            base,
            select: 0,
            banks,
            a12_high: false,
            low_m2: 0,
            latch: 0,
            count: 0,
            reload: false,
            enabled: false,
            cycle: false,
            divide: 0,
            delay: 0,
            pending: false,
        }
    }
    fn sync(&mut self) {
        let r = &self.banks;
        let swap = ((self.select >> 5) & 2) as usize;
        self.base.set_prg_8k(swap, r[6] as isize);
        self.base.set_prg_8k(1, r[7] as isize);
        self.base.set_prg_8k(swap ^ 2, r[15] as isize);
        let first = if self.select & 32 != 0 {
            [r[0], r[8], r[1], r[9]]
        } else {
            [r[0] & !1, r[0] | 1, r[1] & !1, r[1] | 1]
        };
        for (i, b) in first.iter().chain(&r[2..6]).enumerate() {
            self.base
                .set_chr_1k(i ^ ((self.select as usize >> 5) & 4), *b as isize);
        }
    }
    fn tick(&mut self) {
        self.count = if self.reload {
            self.reload = false;
            self.latch | u8::from(self.latch != 0)
        } else if self.count == 0 {
            self.latch
        } else {
            self.count - 1
        };
        if self.count == 0 && self.enabled {
            self.delay = 1;
        }
    }
}
impl Mapper for Rambo {
    fn base(&self) -> &CartBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut CartBase {
        &mut self.base
    }
    fn name(&self) -> &'static str {
        "Tengen RAMBO-1"
    }
    fn cpu_write(&mut self, a: u16, v: u8) {
        if a < 0x8000 {
            return;
        }
        match a & 0xe001 {
            0x8000 => {
                self.select = v;
                self.sync();
            }
            0x8001 => {
                self.banks[(self.select & 15) as usize] = v;
                self.sync();
            }
            0xa000 => self.base.set_mirroring(hv_mirroring(v)),
            0xc000 => self.latch = v,
            0xc001 => {
                self.reload = true;
                self.divide = 0;
                self.cycle = v & 1 != 0;
            }
            0xe000 => {
                self.enabled = false;
                self.delay = 0;
                self.pending = false;
            }
            0xe001 => self.enabled = true,
            _ => {}
        }
    }
    fn ppu_bus_address(&mut self, a: u16) {
        self.a12_high = a & 0x1000 != 0;
    }
    fn cpu_clock(&mut self) {
        if self.delay != 0 {
            self.delay -= 1;
            if self.delay == 0 {
                self.pending = true;
            }
        }
        // RAMBO samples PA12 on M2. A high pulse between samples cannot clock it.
        let qualified = self.a12_high && self.low_m2 == 16;
        self.low_m2 = if self.a12_high {
            0
        } else {
            (self.low_m2 + 1).min(16)
        };
        if self.cycle {
            self.divide = (self.divide + 1) & 3;
            if self.divide == 0 {
                self.tick();
            }
        } else if qualified {
            self.tick();
        }
    }
    fn irq(&self) -> bool {
        self.pending
    }
    fn reset(&mut self, _: bool) {
        self.enabled = false;
        self.pending = false;
        self.delay = 0;
    }
}
