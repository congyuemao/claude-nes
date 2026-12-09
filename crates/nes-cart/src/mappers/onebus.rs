//! NES 2.0 mapper 256: V.R. Technology OneBus (VT01/VT02 famiclone SoCs),
//! standard 2C02 graphics. An MMC3-compatible register set at `$8000-$FFFF`
//! mirrors into the SoC's own registers: `$4100-$410F` for PRG banking, the
//! IRQ and outer banks, and `$2010-$201F` for CHR banking. Outer-bank and
//! bank-size registers extend the MMC3 window to 32 MiB of PRG and CHR.
//! See the NESdev wiki, "NES 2.0 Mapper 256", and FCEUX `onebus.cpp`.
use crate::{CartBase, Mapper, RomInfo};

/// MMC3-style scanline counter clocked by qualified PPU A12 rises. Unlike a
/// Sharp MMC3, reloading 0 never interrupts: only a decrement from 1 to 0
/// does. Games enable the IRQ every frame with the latch at 0 and an `RTI`
/// as the handler, which a firing counter would trap in an IRQ storm.
#[derive(serde::Serialize, serde::Deserialize, Default)]
struct ScanlineIrq {
    latch: u8,
    counter: u8,
    reload: bool,
    enabled: bool,
    pending: bool,
    a12: bool,
    low_clocks: u8,
}

impl ScanlineIrq {
    fn clock(&mut self) {
        let previous = self.counter;
        if previous == 0 || self.reload {
            self.counter = self.latch;
            self.reload = false;
        } else {
            self.counter -= 1;
        }
        if previous != 0 && self.counter == 0 && self.enabled {
            self.pending = true;
        }
    }

    fn address(&mut self, addr: u16) {
        let high = addr & 0x1000 != 0;
        if high && !self.a12 && self.low_clocks >= 4 {
            self.clock();
        }
        if high {
            self.low_clocks = 0;
        }
        self.a12 = high;
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct OneBus {
    base: CartBase,
    /// `$4100-$410F`. `[5]` doubles as the MMC3 bank select (`$8000`).
    cpu: [u8; 16],
    /// `$2010-$201F`.
    ppu: [u8; 16],
    irq: ScanlineIrq,
}

impl OneBus {
    pub fn new(info: &RomInfo) -> Self {
        let mut board = OneBus { base: CartBase::new(info), cpu: [0; 16], ppu: [0; 16], irq: ScanlineIrq::default() };
        board.sync();
        board
    }

    fn sync(&mut self) {
        let (cpu, ppu) = (&self.cpu, &self.ppu);
        // PRG: 8 KiB banks. $410B selects how many low bits the MMC3 banks
        // provide; $410A and $4100's high nibble supply the rest.
        let mode = cpu[0xb] & 7;
        let mask = if mode == 7 { 0xff } else { 0x3f >> mode };
        let block = (usize::from(cpu[0] & 0xf0) << 4) + usize::from(cpu[0xa] & !mask);
        let third = if cpu[0xb] & 0x40 != 0 { cpu[9] } else { 0xfe };
        let swap = usize::from(cpu[5] >> 6 & 1) * 2;
        for (slot, bank) in [(swap, cpu[7]), (1, cpu[8]), (2 - swap, third), (3, 0xff)] {
            self.base.set_prg_8k(slot, (block | usize::from(bank & mask)) as isize);
        }
        // CHR: 1 KiB banks. $201A sets the bank size, $2018 and $4100's low
        // nibble the outer bank.
        let mask = 0xffu8 >> [0, 1, 2, 0, 3, 4, 5, 0][usize::from(ppu[0xa] & 7)];
        let block = (usize::from(cpu[0] & 0x0f) << 11) + (usize::from(ppu[8] & 0x70) << 4) + usize::from(ppu[0xa] & !mask);
        let swap = usize::from(cpu[5] >> 7) * 4;
        let banks = [ppu[6] & !1, ppu[6] | 1, ppu[7] & !1, ppu[7] | 1, ppu[2], ppu[3], ppu[4], ppu[5]];
        for (i, bank) in banks.into_iter().enumerate() {
            self.base.set_chr_1k(i ^ swap, (block | usize::from(bank & mask)) as isize);
        }
        self.base.set_mirroring(super::hv_mirroring(cpu[6]));
    }

    fn write_irq(&mut self, reg: u8, value: u8) {
        match reg {
            0 => self.irq.latch = value,
            1 => self.irq.reload = true,
            2 => {
                self.irq.enabled = false;
                self.irq.pending = false;
            }
            _ => self.irq.enabled = true,
        }
    }
}

impl Mapper for OneBus {
    fn base(&self) -> &CartBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut CartBase {
        &mut self.base
    }
    fn name(&self) -> &'static str {
        "OneBus"
    }

    fn cpu_write(&mut self, addr: u16, value: u8) {
        match addr {
            0x4100..=0x410f => match addr & 0xf {
                1..=4 => self.write_irq((addr & 0xf) as u8 - 1, value),
                reg => {
                    self.cpu[usize::from(reg)] = value;
                    self.sync();
                }
            },
            0x6000..=0x7fff => self.base.write_prg_ram(addr, value),
            0x8000..=0xffff => match addr & 0xe001 {
                0x8000 => {
                    self.cpu[5] = (self.cpu[5] & 0x38) | (value & 0xc7);
                    self.sync();
                }
                0x8001 => {
                    match self.cpu[5] & 7 {
                        reg @ 0..=1 => self.ppu[6 + usize::from(reg)] = value,
                        reg @ 2..=5 => self.ppu[usize::from(reg)] = value,
                        reg => self.cpu[usize::from(reg) + 1] = value,
                    }
                    self.sync();
                }
                0xa000 => {
                    self.cpu[6] = value;
                    self.sync();
                }
                0xa001 => {}
                0xc000 => self.write_irq(0, value),
                0xc001 => self.write_irq(1, value),
                0xe000 => self.write_irq(2, value),
                _ => self.write_irq(3, value),
            },
            _ => {}
        }
    }

    fn snoop_cpu_write(&mut self, addr: u16, value: u8) {
        if self.owns_ppu_address(addr) {
            self.ppu[usize::from(addr & 0xf)] = value;
            self.sync();
        }
    }

    fn owns_ppu_address(&self, addr: u16) -> bool {
        (0x2010..=0x201f).contains(&addr)
    }

    fn ppu_bus_address(&mut self, addr: u16) {
        self.irq.address(addr);
    }

    fn cpu_clock(&mut self) {
        if !self.irq.a12 && self.irq.low_clocks < 4 {
            self.irq.low_clocks += 1;
        }
    }

    fn irq(&self) -> bool {
        self.irq.pending
    }

    fn reset(&mut self, soft: bool) {
        if !soft {
            self.cpu = [0; 16];
            self.ppu = [0; 16];
            self.irq = ScanlineIrq::default();
        }
        self.sync();
    }

    crate::mapper::impl_mapper_state!();
}
