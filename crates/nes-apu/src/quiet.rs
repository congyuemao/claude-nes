//! Skipping cycles in which nothing happens.
//!
//! Between two timer expiries, frame sequencer steps and register accesses the
//! APU only counts down. After each full clock it works out how many of the
//! coming cycles are like that. Those cost one decrement each, and the
//! counters catch up in one step (`settle`) when the next event or register
//! access arrives. Levels, interrupts and DMA requests do not change meanwhile.

use super::Apu;

/// Cycles until the (`ticks` + 1)th tick of a unit that ticks every other
/// cycle, starting with the next one or the one after it.
fn every_other(ticks: u32, starts_now: bool) -> u32 {
    ticks.saturating_mul(2).saturating_add(u32::from(!starts_now))
}

impl Apu {
    /// Count the coming cycles that `clock` may skip.
    pub(super) fn plan_quiet(&mut self) {
        let pending = [&self.pulse[0].length, &self.pulse[1].length, &self.triangle.length, &self.noise.length]
            .iter()
            .any(|length| length.pending());
        let Some(sample_ticks) = self.dmc.quiet_ticks().filter(|_| !pending) else { return };
        let get = self.next_cycle & 1 == 0;
        let cycles = self
            .frame
            .quiet_cycles(self.region)
            .min(self.triangle.quiet_ticks())
            .min(every_other(sample_ticks, get))
            .min(every_other(self.pulse[0].quiet_ticks(), !get))
            .min(every_other(self.pulse[1].quiet_ticks(), !get))
            .min(every_other(self.noise.quiet_ticks(), !get));
        self.planned = cycles;
        self.quiet = cycles;
    }

    /// Bring every counter to the present and end the quiet stretch.
    pub fn settle(&mut self) {
        let cycles = self.planned - self.quiet;
        self.planned = 0;
        self.quiet = 0;
        if cycles == 0 {
            return;
        }
        let gets = (cycles + u32::from(self.next_cycle & 1 == 0)) / 2;
        let puts = cycles - gets;
        self.next_cycle = self.next_cycle.wrapping_add(u64::from(cycles));
        self.frame.skip(cycles);
        self.triangle.skip(cycles);
        self.dmc.skip(gets);
        self.pulse[0].skip(puts);
        self.pulse[1].skip(puts);
        self.noise.skip(self.region, puts);
    }
}
