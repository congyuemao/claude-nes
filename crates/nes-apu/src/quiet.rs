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
        #[cfg(test)]
        if self.plain {
            return;
        }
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

#[cfg(test)]
mod tests {
    use crate::{Apu, AudioResampler, Region};

    #[test]
    fn skipping_quiet_cycles_never_shows() {
        for (seed, region) in [(1u32, Region::Ntsc), (2, Region::Pal), (3, Region::Dendy), (4, Region::Ntsc)] {
            let mut random = 0x5bd1_e995 ^ seed;
            let mut next = || {
                random ^= random << 13;
                random ^= random >> 17;
                random ^= random << 5;
                random >> 4
            };
            let mut slow = Apu::new(region);
            slow.plain = true;
            let mut fast = Apu::new(region);
            // Give one sample level at a time, and as few as possible.
            let mut each = AudioResampler::new(region.cpu_hz(), 48_000);
            let mut few = AudioResampler::new(region.cpu_hz(), 48_000);
            let (mut each_out, mut few_out) = (Vec::new(), Vec::new());
            let mut skipped = 0u64;
            let mut fetching = None;
            for step in 0..6_000 {
                let cycles = match next() % 16 {
                    0 => next() % 40_000,
                    1..=4 => next() % 1_000,
                    _ => next() % 12,
                };
                for _ in 0..cycles {
                    slow.clock();
                    fast.clock();
                    skipped += u64::from(fast.quiet != 0);
                    assert_eq!(slow.output().to_bits(), fast.output().to_bits(), "{region:?} step {step}: level");
                    assert_eq!(slow.irq(), fast.irq(), "{region:?} step {step}: IRQ");
                    assert_eq!(slow.dmc_halt_pulse(), fast.dmc_halt_pulse(), "{region:?} step {step}: halt");
                    let pending = slow.dmc_dma_pending();
                    assert_eq!(pending, fast.dmc_dma_pending(), "{region:?} step {step}: DMA");
                    if pending {
                        fetching = Some(2 + next() % 3);
                    }
                    if let Some(wait) = &mut fetching {
                        *wait -= 1;
                        if *wait == 0 {
                            fetching = None;
                            let byte = next() as u8;
                            slow.dmc_dma_complete(byte);
                            fast.dmc_dma_complete(byte);
                        }
                    }
                    each.push(slow.output());
                    each.settle();
                    few.push(fast.output());
                }
                assert_eq!(slow.peek_status(), fast.peek_status(), "{region:?} step {step}: status");
                if step % 7 == 0 {
                    fast.settle();
                    let states = [&slow, &fast].map(|apu| bincode::serialize(apu).unwrap());
                    assert!(states[0] == states[1], "{region:?} step {step}: state");
                    each.drain(&mut each_out);
                    few.drain(&mut few_out);
                    assert!(each_out == few_out, "{region:?} step {step}: samples");
                    each_out.clear();
                    few_out.clear();
                }
                match next() % 12 {
                    0 => assert_eq!(slow.read_status(), fast.read_status(), "{region:?} step {step}: $4015"),
                    1 => {
                        slow.reset(true);
                        fast.reset(true);
                        fetching = None;
                    }
                    2..=4 => {
                        slow.write(0x4015, 0x1f);
                        fast.write(0x4015, 0x1f);
                    }
                    _ => {
                        let (register, value) = (0x4000 + (next() % 0x18) as u16, next() as u8);
                        slow.write(register, value);
                        fast.write(register, value);
                    }
                }
            }
            assert!(skipped > 1_000_000, "{region:?}: only {skipped} cycles skipped");
        }
    }
}
