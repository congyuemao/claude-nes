use super::{a12::A12, hv_mirroring};
use crate::{CartBase, Mapper, Mirroring, NtSource, RomInfo};

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Tc0190 {
    base: CartBase,
    /// A mapper 33 image that writes the IRQ or mirroring registers at
    /// `$C000-$FFFF` is a TC0690 (mapper 48) with a mislabeled iNES 1.0
    /// header: the TC0190 has nothing there. NES 2.0 headers are taken at
    /// their word. Save states had no room for this, so they tell it by
    /// `UPGRADED` in place of the header's mirroring, which this board does
    /// not use. Players up to v0.4.0 went by the traces of a TC0690: only it
    /// follows A12 and has IRQ registers. But it need not have used them yet.
    #[serde(skip)]
    upgraded: bool,
    #[serde(skip)]
    ines1: bool,
    edge: A12,
    latch: u8,
    count: u8,
    reload: bool,
    enabled: bool,
    delay: u8,
    pending: bool,
}
/// No header can ask for this one.
const UPGRADED: Mirroring = Mirroring::SingleScreenB;

impl Tc0190 {
    pub fn new(i: &RomInfo) -> Self {
        let mut base = CartBase::new(i);
        base.set_prg_16k(1, -1);
        base.prg_ram_enabled = i.nes2 || i.battery;
        Self {
            base,
            upgraded: false,
            ines1: !i.nes2,
            edge: A12::idle(),
            latch: 0,
            count: 0,
            reload: false,
            enabled: false,
            delay: 0,
            pending: false,
        }
    }

    fn tc0690(&self) -> bool {
        self.base.mapper_id == 48 || self.upgraded
    }

    fn keep_wiring(&mut self, live: &mut Self) -> Result<(), String> {
        self.ines1 = live.ines1;
        let irq_used = self.latch != 0 || self.count != 0 || self.reload
            || self.enabled || self.delay != 0 || self.pending;
        let traces = irq_used || self.edge.in_use() || self.base.header_mirroring == UPGRADED;
        self.upgraded = live.upgraded || (self.ines1 && self.base.mapper_id == 33 && traces);
        if self.upgraded {
            self.base.header_mirroring = UPGRADED;
        }
        Ok(())
    }
}

impl Mapper for Tc0190 {
    crate::mapper::impl_mapper_state!(keep_wiring);

    fn base(&self) -> &CartBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut CartBase {
        &mut self.base
    }
    fn hooks(&self) -> crate::Hooks {
        crate::Hooks { audio: false, ..crate::Hooks::ALL }
    }
    fn name(&self) -> &'static str {
        if self.tc0690() {
            "Taito TC0690"
        } else {
            "Taito TC0190"
        }
    }
    fn cpu_write(&mut self, a: u16, v: u8) {
        if a < 0x8000 {
            if a >= 0x6000 {
                self.base.write_prg_ram(a, v);
            }
            return;
        }
        if a >= 0xc000 && self.ines1 && self.base.mapper_id == 33 {
            self.upgraded = true;
            self.base.header_mirroring = UPGRADED;
        }
        match a & 0xe003 {
            0x8000 | 0x8001 => {
                self.base.set_prg_8k((a & 1) as usize, (v & 63) as isize);
                if !self.tc0690() && a & 1 == 0 {
                    self.base.set_mirroring(hv_mirroring(v >> 6));
                }
            }
            0x8002 | 0x8003 => self.base.set_chr_2k((a & 1) as usize, v as isize),
            0xa000..=0xa003 => self.base.set_chr_1k(4 + (a & 3) as usize, v as isize),
            _ if !self.tc0690() => {}
            0xc000 => self.latch = !v,
            0xc001 => {
                self.reload = true;
                self.pending = false;
                self.delay = 0;
            }
            0xc002 => self.enabled = true,
            0xc003 => {
                self.enabled = false;
                self.delay = 0;
                self.pending = false;
            }
            0xe000 => self.base.set_mirroring(hv_mirroring(v >> 6)),
            _ => {}
        }
    }
    fn cpu_clock(&mut self) {
        self.edge.clock();
        if self.delay > 0 {
            self.delay -= 1;
            if self.delay == 0 {
                self.pending = true;
            }
        }
    }
    fn ppu_bus_address(&mut self, a: u16) {
        if self.tc0690() && self.edge.address(a, 3) {
            self.count = if self.reload || self.count == 0 {
                self.latch
            } else {
                self.count - 1
            };
            self.reload = false;
            if self.count == 0 && self.enabled {
                self.delay = 4;
            }
        }
    }
    fn irq(&self) -> bool {
        self.pending
    }
    fn reset(&mut self, _: bool) {
        self.delay = 0;
        self.enabled = false;
        self.pending = false;
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct X1 {
    base: CartBase,
    chr: [u8; 6],
    swap: usize,
    ram: [bool; 3],
    latch: u8,
    counter: u16,
    control: u8,
    /// Bit 7 of the two 2 KiB CHR banks selects the nametable page: the X1-005 wiring that
    /// got its own number, 207, after iNES. Its game (Fudou Myouou Den) is still found
    /// under mapper 80, where that bit has nothing to select with up to 128 KiB of CHR
    /// ROM. So on such an iNES 1.0 image the first bank that sets it tells the wiring.
    /// Not in save states, but the banks and nametables there show it.
    /// https://www.nesdev.org/wiki/INES_Mapper_207
    #[serde(skip)]
    chr_picks_nametable: bool,
    #[serde(skip)]
    may_be_207: bool,
}
impl X1 {
    fn restore(&mut self, live: &Self) -> Result<(), String> {
        if !matches!(self.swap, 0 | 4) {
            return Err("Invalid Taito CHR slot".into());
        }
        self.may_be_207 = live.may_be_207;
        let one_page = self.base.nt_map == [NtSource::Ciram(0); 4];
        self.chr_picks_nametable = live.chr_picks_nametable
            || (self.may_be_207 && (one_page || self.chr[..2].iter().any(|bank| bank & 0x80 != 0)));
        Ok(())
    }

    pub fn new(i: &RomInfo) -> Self {
        let mut base = CartBase::new(i);
        base.set_prg_8k(3, -1);
        base.prg_ram_enabled = false;
        base.prg_ram
            .resize(if i.mapper == 82 { 5120 } else { 128 }, 0);
        if base.battery {
            // NES 2.0 cannot express 5 KiB, whatever the header says instead.
            base.battery_offset = 0;
            base.battery_len = base.prg_ram.len();
        }
        Self {
            base,
            chr: [0; 6],
            swap: 0,
            ram: [false; 3],
            latch: 0,
            counter: 17,
            control: 0,
            chr_picks_nametable: i.mapper == 207,
            may_be_207: i.mapper == 80 && !i.nes2 && (1..=0x20000).contains(&i.chr_rom.len()),
        }
    }
    fn sync(&mut self) {
        for i in 0..8 {
            let bank = if i < 4 {
                (self.chr[i / 2] & !1) | (i as u8 & 1)
            } else {
                self.chr[i - 2]
            };
            self.base.set_chr_1k(i ^ self.swap, bank as isize);
            if i < 4 && self.chr_picks_nametable {
                self.base.set_nametable(i, NtSource::Ciram(bank >> 7));
            }
        }
    }
    fn ram_index(&self, a: u16) -> Option<usize> {
        if self.base.mapper_id == 82 {
            if (0x6000..0x7400).contains(&a) && self.ram[((a - 0x6000) >> 11) as usize] {
                Some((a - 0x6000) as usize)
            } else {
                None
            }
        } else if a >> 8 == 0x7f && self.ram[0] {
            Some((a & 127) as usize)
        } else {
            None
        }
    }
    fn read(&self, a: u16, b: u8) -> u8 {
        if a >= 0x8000 {
            return self.base.read_prg(a);
        }
        self.ram_index(a)
            .map_or(if self.base.mapper_id == 82 { 0 } else { b }, |i| {
                self.base.prg_ram[i]
            })
    }
    fn reload(&mut self, extra: bool) {
        self.counter = (if self.latch == 0 {
            1
        } else {
            (u16::from(self.latch) + 1) * 16
        }) + if extra { 16 } else { 0 };
    }
}
impl Mapper for X1 {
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
        if self.base.mapper_id == 82 {
            "Taito X1-017"
        } else {
            "Taito X1-005"
        }
    }
    fn cpu_read(&mut self, a: u16, b: u8) -> u8 {
        self.read(a, b)
    }
    fn cpu_peek(&self, a: u16) -> u8 {
        self.read(a, 0)
    }
    fn cpu_write(&mut self, a: u16, v: u8) {
        if let Some(i) = self.ram_index(a) {
            self.base.prg_ram[i] = v;
            return;
        }
        let x17 = self.base.mapper_id == 82;
        let addr = if x17 { a } else { a | 0x80 };
        match addr {
            0x7ef0..=0x7ef5 => {
                self.chr[(addr & 15) as usize] = v;
                self.chr_picks_nametable |= self.may_be_207 && addr <= 0x7ef1 && v & 0x80 != 0;
                self.sync();
            }
            0x7ef6 => {
                if !self.chr_picks_nametable {
                    self.base.set_mirroring(hv_mirroring(v ^ 1));
                }
                if x17 {
                    self.swap = ((v & 2) * 2) as usize;
                    self.sync();
                }
            }
            0x7ef7..=0x7ef9 if x17 => {
                let i = (addr - 0x7ef7) as usize;
                self.ram[i] = v == [0xca, 0x69, 0x84][i];
            }
            0x7ef8 | 0x7ef9 => self.ram[0] = v == 0xa3,
            0x7efa..=0x7eff if !x17 => self
                .base
                .set_prg_8k(((addr - 0x7efa) / 2) as usize, (v & 63) as isize),
            0x7efa..=0x7efc => self
                .base
                .set_prg_8k((addr - 0x7efa) as usize, ((v >> 2) & 15) as isize),
            0x7efd => {
                self.latch = v;
                if self.control & 1 == 0 {
                    self.reload(true);
                }
            }
            0x7efe => {
                self.control = v;
                if v & 1 == 0 {
                    self.reload(true);
                }
            }
            0x7eff => self.reload(false),
            _ => {}
        }
    }
    fn cpu_clock(&mut self) {
        if self.control & 5 == 1 {
            self.counter = self.counter.saturating_sub(1);
        }
    }
    fn irq(&self) -> bool {
        self.control & 2 != 0 && self.counter == 0
    }
    fn reset(&mut self, _: bool) {
        self.control = 0;
        self.ram = [false; 3];
        self.reload(true);
    }
}

#[test]
fn restore_rejects_invalid_taito_chr_slot() {
    let mut m = X1::new(&super::tests::info(82, 0, 2, 1));
    crate::mapper::rejects(&mut m, |s| s.swap = 2);
}
