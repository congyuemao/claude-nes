//! Konami VRC2/4 pin decoding and the IRQ circuit shared with VRC6/7.
use super::{hv_mirroring, single_screen};
use crate::{CartBase, Mapper, Mirroring, RomInfo};

pub(super) fn mirroring(value: u8) -> Mirroring {
    if value & 2 == 0 {
        hv_mirroring(value)
    } else {
        single_screen(value & 1 != 0)
    }
}

#[derive(serde::Serialize, serde::Deserialize, Default)]
pub(super) struct VrcIrq {
    pub latch: u8,
    counter: u8,
    control: u8,
    prescaler: i16,
    pub pending: bool,
}

impl VrcIrq {
    pub fn control(&mut self, value: u8) {
        self.pending = false;
        self.control = value;
        if value & 2 != 0 {
            self.counter = self.latch;
            self.prescaler = 341;
        }
    }
    pub fn acknowledge(&mut self) {
        self.pending = false;
        self.control = (self.control & !2) | ((self.control & 1) << 1);
    }
    pub fn clock(&mut self) {
        if self.control & 2 == 0 {
            return;
        }
        if self.control & 4 == 0 {
            self.prescaler -= 3;
            if self.prescaler > 0 {
                return;
            }
            self.prescaler += 341;
        }
        if self.counter == 255 {
            self.counter = self.latch;
            self.pending = true;
        } else {
            self.counter += 1;
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Vrc24 {
    base: CartBase,
    pins: (u16, u16),
    /// Submapper 0 leaves the wiring open: both candidates until the first
    /// CHR register write whose low address bits match only one of them.
    /// Not saved: a state keeps the resolved `pins`.
    #[serde(skip)]
    candidates: Option<((u16, u16), (u16, u16))>,
    vrc2: bool,
    microwire: bool,
    latch: u8,
    chr: [u16; 8],
    prg: u8,
    swap: usize,
    irq: VrcIrq,
}

impl Vrc24 {
    pub fn new(info: &RomInfo) -> Self {
        let (first, second) = match info.mapper {
            21 => ((2, 4), (64, 128)),
            23 => ((1, 2), (4, 8)),
            25 => ((2, 1), (8, 4)),
            _ => ((2, 1), (2, 1)),
        };
        let pins = match info.submapper {
            0 => (first.0 | second.0, first.1 | second.1),
            2 => second,
            _ => first,
        };
        // Unspecified boards (submapper 0) may be a VRC2 with its one-bit
        // $6000 latch, a VRC2 with battery RAM that has no enable bit, or a
        // VRC4 with RAM it enables at $9002 — iNES 1.0 cannot say which, nor
        // whether RAM without a battery is fitted. Plain, always-enabled RAM
        // serves all three: the latch reads back the same low bit.
        let unknown = info.submapper == 0 && info.mapper != 22;
        let vrc2 = info.mapper == 22 || info.submapper == 3;
        let has_ram = unknown || info.battery || (info.nes2 && info.total_prg_ram() != 0);
        let microwire = !has_ram && vrc2;
        let mut base = CartBase::new(info);
        if unknown && base.prg_ram.len() < 0x2000 {
            base.prg_ram.resize(0x2000, 0);
        }
        base.prg_ram_enabled = (vrc2 && has_ram) || unknown;
        base.set_prg_16k(1, -1);
        Self {
            base,
            pins,
            candidates: (unknown && info.mapper != 22).then_some((first, second)),
            vrc2,
            microwire,
            latch: 0,
            chr: std::array::from_fn(|slot| (slot as u16) << usize::from(info.mapper == 22)),
            prg: 0,
            swap: 0,
            irq: VrcIrq::default(),
        }
    }
    /// Boards of unknown kind keep their RAM enabled (see `new`).
    fn unknown_ram(&self) -> bool {
        self.base.submapper == 0 && self.base.mapper_id != 22
    }

    fn read(&self, addr: u16, bus: u8) -> u8 {
        if self.microwire && (0x6000..0x7000).contains(&addr) {
            (bus & !1) | self.latch
        } else if (0x7000..0x8000).contains(&addr) && self.base.prg_ram.len() < 8192 {
            bus
        } else {
            self.base.cpu_read(addr, bus)
        }
    }
}

impl Mapper for Vrc24 {
    crate::mapper::impl_mapper_state!();

    fn base(&self) -> &CartBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut CartBase {
        &mut self.base
    }
    fn hooks(&self) -> crate::Hooks {
        crate::Hooks { ppu_bus_address: false, audio: false, ppu_in_step: false, ..crate::Hooks::ALL }
    }
    fn name(&self) -> &'static str {
        if self.vrc2 {
            "VRC2"
        } else {
            "VRC4"
        }
    }
    fn cpu_read(&mut self, addr: u16, bus: u8) -> u8 {
        self.read(addr, bus)
    }
    fn cpu_peek(&self, addr: u16) -> u8 {
        self.read(addr, 0)
    }
    fn cpu_write(&mut self, addr: u16, value: u8) {
        if let (Some((a, b)), 0xb000..=0xefff) = (self.candidates, addr) {
            let (on_a, on_b) = (addr & (a.0 | a.1) != 0, addr & (b.0 | b.1) != 0);
            if on_a != on_b {
                self.pins = if on_a { a } else { b };
                self.candidates = None;
            }
        }
        let port = usize::from(addr & self.pins.0 != 0) + 2 * usize::from(addr & self.pins.1 != 0);
        match addr >> 12 {
            6 if self.microwire => self.latch = value & 1,
            6 | 7 if addr < 0x7000 || self.base.prg_ram.len() >= 8192 => {
                self.base.write_prg_ram(addr, value)
            }
            8 => {
                self.prg = value & 31;
                self.base.set_prg_8k(self.swap, self.prg as isize);
            }
            9 if self.vrc2 => self.base.set_mirroring(hv_mirroring(value)),
            9 if port == 0 => self.base.set_mirroring(mirroring(value)),
            9 if port == 2 => {
                self.swap = (value & 2) as usize;
                self.base.prg_ram_enabled = value & 1 != 0 && !self.microwire || self.unknown_ram();
                self.base.set_prg_8k(self.swap, self.prg as isize);
                self.base.set_prg_8k(self.swap ^ 2, -2);
            }
            10 => self.base.set_prg_8k(1, (value & 31) as isize),
            11..=14 => {
                let slot = ((addr as usize >> 12) - 11) * 2 + port / 2;
                let bank = &mut self.chr[slot];
                if port & 1 == 0 {
                    *bank = (*bank & !15) | (value & 15) as u16;
                } else {
                    let mask = if self.vrc2 { 15 } else { 31 };
                    *bank = (*bank & 15) | (((value & mask) as u16) << 4);
                }
                self.base.set_chr_1k(
                    slot,
                    (*bank >> usize::from(self.base.mapper_id == 22)) as isize,
                );
            }
            15 if !self.vrc2 => match port {
                0 => self.irq.latch = (self.irq.latch & 0xf0) | (value & 15),
                1 => self.irq.latch = (self.irq.latch & 15) | (value << 4),
                2 => self.irq.control(value),
                _ => self.irq.acknowledge(),
            },
            _ => {}
        }
    }
    fn cpu_clock(&mut self) {
        self.irq.clock();
    }
    fn irq(&self) -> bool {
        self.irq.pending
    }
    fn reset(&mut self, _: bool) {
        self.irq = VrcIrq::default();
    }
}
