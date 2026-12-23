//! What happens in every CPU cycle.
//!
//! Timing model (same idea as Mesen): a master clock counter. Every CPU bus access is one
//! CPU cycle split in two halves. The PPU belongs at the master clock at both halves,
//! the APU and the cartridge are clocked once per CPU cycle at the start, and the interrupt
//! lines are sampled at the end of each cycle (so the 6502 "poll on the second-to-last
//! cycle" behavior falls out naturally).
//!
//! The PPU does not have to run at every half cycle to give the right answer. Unless the
//! board ties the two sides together (`Hooks::ppu_in_step`), it is left behind until
//! something could tell the difference: a register access, a write to the board, or the
//! start or end of vertical blanking. It then catches up, whole tiles at a time.

use super::{Nes, Region};

/// Master clocks in the first and second half of a CPU cycle, and how far the
/// PPU's clock edge trails the CPU's.
pub(super) fn half_cycle_clocks(region: Region) -> (i64, i64, i64) {
    match region {
        Region::Ntsc => (6, 6, 1),
        Region::Pal => (8, 8, 1),
        Region::Dendy => (7, 8, 1),
    }
}

impl Nes {
    /// Let the PPU reach the present if it could have changed something the
    /// console sees by itself.
    #[inline]
    fn clock_ppu(&mut self) {
        let now = self.master_clock - self.ppu_offset;
        if now >= self.ppu_due {
            self.ppu.run_until(now, &mut *self.cart);
            if !self.hooks.ppu_in_step {
                self.ppu_due = self.ppu.next_event();
            }
        }
    }

    /// Bring the PPU to the present: before anything looks at it, changes it
    /// or changes what it reads from the cartridge.
    pub(super) fn catch_up_ppu(&mut self) {
        self.ppu.run_until(self.master_clock - self.ppu_offset, &mut *self.cart);
        self.ppu.draw_waiting_pixels();
        if !self.hooks.ppu_in_step {
            self.ppu_due = self.ppu.next_event();
        }
    }

    #[inline]
    pub(crate) fn start_cycle(&mut self, for_read: bool) {
        self.master_clock += if for_read { self.start_clocks - 1 } else { self.start_clocks + 1 };
        self.cycle_count = self.cycle_count.wrapping_add(1);
        self.clock_ppu();
        // The 2A03 transfers its $4016 output latch to the pins when a put cycle begins.
        if self.cycle_count & 1 != 0 {
            if let Some(value) = self.pending_strobe.take() {
                for (controller, peripheral) in self.controllers.iter_mut().zip(&mut self.peripherals) {
                    peripheral.write_strobe(value, controller.strobe);
                    controller.write_strobe(value);
                }
            }
        }
        self.apu.clock();
        if self.apu.dmc_dma_pending() {
            self.start_dmc_dma();
        }
        if self.hooks.cpu_clock {
            self.cart.cpu_clock();
        }
        if let Some(r) = &mut self.resampler {
            let expansion = if self.hooks.audio { self.cart.audio_output() } else { 0.0 };
            r.push(self.apu.output() + expansion);
        }
    }

    #[inline]
    pub(crate) fn end_cycle(&mut self, for_read: bool) {
        self.master_clock += if for_read { self.end_clocks + 1 } else { self.end_clocks - 1 };
        self.clock_ppu();

        // NMI: edge detector sampled during phi2 of each cycle.
        self.prev_need_nmi = self.need_nmi;
        let nmi_line = self.ppu.nmi_output();
        if !self.prev_nmi_line && nmi_line {
            self.need_nmi = true;
        }
        self.prev_nmi_line = nmi_line;

        // IRQ: level sampled; what matters is the state at the end of the second-to-last cycle.
        self.prev_run_irq = self.run_irq;
        self.run_irq = (self.apu.irq() || (self.hooks.irq && self.cart.irq())) && (self.p & crate::cpu::FLAG_I) == 0;
    }

    /// Bring every device to the present. The public functions that run the
    /// console end with this, so whoever looks at it sees a consistent whole.
    pub(super) fn settle(&mut self) {
        self.catch_up_ppu();
        self.apu.settle();
        if let Some(r) = &mut self.resampler {
            r.settle();
        }
    }

    /// One CPU read cycle (with DMA hijacking and full device clocking).
    #[inline]
    pub(crate) fn read(&mut self, addr: u16) -> u8 {
        if self.need_halt || self.apu.dmc_halt_pulse() {
            self.run_dma(addr);
        }
        self.start_cycle(true);
        let v = self.bus_read(addr);
        self.end_cycle(true);
        v
    }

    /// One CPU write cycle.
    #[inline]
    pub(crate) fn write(&mut self, addr: u16, value: u8) {
        self.start_cycle(false);
        self.bus_write(addr, value);
        self.end_cycle(false);
    }
}
