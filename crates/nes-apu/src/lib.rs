//! Cycle-driven NES APU. Call [`Apu::clock`] before the CPU bus access,
//! including on stalled cycles. Poll DMC DMA after clocking and after writes.
//! Cycle zero is a DMA get. Even cycles are gets, odd cycles are puts.

mod bandlimit;
mod dmc;
mod frame_counter;
mod noise;
mod pulse;
mod quiet;
mod resampler;
#[cfg(test)]
mod tests;
mod triangle;
mod units;

use dmc::Dmc;
use frame_counter::{Clocks, FrameCounter};
use noise::Noise;
use pulse::Pulse;
pub use resampler::{AudioHistory, AudioResampler, LegacyAudioHistory};
use triangle::Triangle;

pub const NTSC_CPU_HZ: f64 = 1_789_772.727_272_7;
pub const PAL_CPU_HZ: f64 = 1_662_607.031_25;
pub const DENDY_CPU_HZ: f64 = 1_773_447.5;

/// The TV system, which sets the clock rates and the PPU frame layout.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Region {
    Ntsc,
    Pal,
    /// Famiclones sold in Russia and elsewhere: a PAL frame with NTSC-like CPU timing.
    Dendy,
}

impl Region {
    pub fn cpu_hz(self) -> f64 {
        match self {
            Region::Ntsc => NTSC_CPU_HZ,
            Region::Pal => PAL_CPU_HZ,
            Region::Dendy => DENDY_CPU_HZ,
        }
    }

    pub fn frame_rate(self) -> f64 {
        match self {
            Region::Ntsc => 60.098_813_897_4,
            Region::Pal | Region::Dendy => 50.006_978,
        }
    }
}

/// Five digital channels, the frame sequencer and the two nonlinear DAC groups.
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Apu {
    region: Region,
    next_cycle: u64,
    frame: FrameCounter,
    pulse: [Pulse; 2],
    triangle: Triangle,
    noise: Noise,
    dmc: Dmc,
    // Unused. Kept so save states keep their bincode layout.
    reserved: u8,
    // Memo of the last mixer evaluation (channel levels -> output). The mixer runs once
    // per CPU cycle while the levels change far less often.
    #[serde(skip)]
    mix_cache: std::cell::Cell<(u32, f32)>,
    // The channel levels may differ from the memo.
    #[serde(skip, default = "stale")]
    mix_stale: std::cell::Cell<bool>,
    // Cycles that `clock` may still skip, out of those planned (see `quiet`).
    #[serde(skip)]
    quiet: u32,
    #[serde(skip)]
    planned: u32,
    /// Skip nothing, to have something to compare with.
    #[cfg(test)]
    #[serde(skip)]
    plain: bool,
}

fn stale() -> std::cell::Cell<bool> {
    std::cell::Cell::new(true)
}

impl Apu {
    /// Power on immediately before the first CPU reset bus cycle.
    pub fn new(region: Region) -> Self {
        Self {
            region,
            next_cycle: 0,
            frame: FrameCounter::new(),
            pulse: [Pulse::new(true), Pulse::new(false)],
            triangle: Triangle::default(),
            noise: Noise::new(),
            dmc: Dmc::new(),
            reserved: 0,
            mix_cache: std::cell::Cell::new((u32::MAX, 0.0)),
            mix_stale: stale(),
            quiet: 0,
            planned: 0,
            #[cfg(test)]
            plain: false,
        }
    }

    /// Whether a loaded state is one the APU could be in. Returns what is not.
    pub fn check(&self, region: Region) -> Result<(), &'static str> {
        let sound = self.region == region
            && self.pulse.iter().all(Pulse::plausible)
            && self.triangle.plausible()
            && self.noise.plausible()
            && self.dmc.plausible();
        match (sound, self.frame.plausible(region)) {
            (true, true) => Ok(()),
            (false, _) => Err("sound channel"),
            (_, false) => Err("sound frame counter"),
        }
    }

    /// Change the clock tables. Channel register values and DMA state survive.
    pub fn set_region(&mut self, region: Region) {
        self.settle();
        self.region = region;
        self.frame.set_region(region);
    }

    /// A soft reset enters the CPU reset bus sequence with $4015 cleared
    /// and the last $4017 setting reapplied. A hard reset restores power-on state.
    pub fn reset(&mut self, soft: bool) {
        if !soft {
            *self = Self::new(self.region);
            return;
        }
        self.write(0x4015, 0);
        // Resettable dividers and internal counters are distinct from their
        // programming latches. See NESdev's CPU power up state and talk page.
        self.pulse[0].reset();
        self.pulse[1].reset();
        self.triangle.reset();
        self.noise.reset();
        self.dmc.reset();
        let clocks = self.frame.reset(self.next_cycle & 1 == 0);
        self.frame_clocks(clocks);
    }

    /// Advance exactly one CPU cycle, before its memory access.
    #[inline]
    pub fn clock(&mut self) {
        if self.quiet != 0 {
            self.quiet -= 1;
        } else {
            self.clock_units();
        }
    }

    fn clock_units(&mut self) {
        self.settle();
        self.mix_stale.set(true);
        let get = self.next_cycle & 1 == 0;
        self.next_cycle = self.next_cycle.wrapping_add(1);
        self.triangle.tick();
        self.dmc.tick(self.region, get);
        if !get {
            self.pulse[0].tick();
            self.pulse[1].tick();
            self.noise.tick(self.region);
        }
        let clocks = self.frame.tick(self.region, get);
        self.frame_clocks(clocks);
        self.pulse[0].length.commit();
        self.pulse[1].length.commit();
        self.triangle.length.commit();
        self.noise.length.commit();
        self.plan_quiet();
    }

    fn frame_clocks(&mut self, clocks: Clocks) {
        if clocks.quarter {
            self.pulse[0].envelope.quarter_frame();
            self.pulse[1].envelope.quarter_frame();
            self.triangle.quarter_frame();
            self.noise.envelope.quarter_frame();
        }
        if clocks.half {
            // blargg 10.len_halt_timing: the bus write follows this edge,
            // so halt is sampled before the write. (Length::commit handles
            // 11.len_reload_timing.)
            self.pulse[0].half_frame();
            self.pulse[1].half_frame();
            self.triangle.length.half_frame();
            self.noise.length.half_frame();
        }
    }

    /// Write an APU register. Unmapped addresses have no effect.
    pub fn write(&mut self, addr: u16, value: u8) {
        self.settle();
        self.mix_stale.set(true);
        let get = self.next_cycle & 1 != 0; // Parity of the cycle just clocked.
        match addr {
            0x4000..=0x4007 => {
                let channel = ((addr >> 2) & 1) as usize;
                self.pulse[channel].write(addr & 3, value);
            }
            0x4008..=0x400b => self.triangle.write(addr & 3, value),
            0x400c..=0x400f => self.noise.write(addr & 3, value),
            0x4010..=0x4013 => self.dmc.write(addr & 3, value),
            0x4015 => {
                self.pulse[0].length.enable(value & 1 != 0);
                self.pulse[1].length.enable(value & 2 != 0);
                self.triangle.length.enable(value & 4 != 0);
                self.noise.length.enable(value & 8 != 0);
                self.dmc.enable(value & 16 != 0, get);
            }
            0x4017 => self.frame.write(value, get),
            _ => {}
        }
    }

    fn length_status(&self) -> u8 {
        u8::from(self.pulse[0].length.active())
            | (u8::from(self.pulse[1].length.active()) << 1)
            | (u8::from(self.triangle.length.active()) << 2)
            | (u8::from(self.noise.length.active()) << 3)
    }

    /// Read $4015 and acknowledge the frame interrupt. Bit 5 is returned as zero.
    pub fn read_status(&mut self) -> u8 {
        self.settle();
        let status = self.peek_status();
        self.frame.acknowledge();
        status
    }

    /// Read the $4015 value without affecting interrupt flags.
    pub fn peek_status(&self) -> u8 {
        self.length_status()
            | (u8::from(self.dmc.active()) << 4)
            | (u8::from(self.frame.status_flag) << 6)
            | (u8::from(self.dmc.irq) << 7)
    }

    /// The level on the APU's IRQ output.
    pub fn irq(&self) -> bool {
        self.frame.irq || self.dmc.irq
    }

    /// Claim one fetch on its first eligible halt cycle. After a successful
    /// poll the CPU owns halt retries and alignment until it delivers the byte.
    #[inline]
    pub fn dmc_dma_pending(&mut self) -> bool {
        self.quiet == 0 && self.dmc.poll()
    }

    /// A reload aborted by a sample stop holds RDY for just the next CPU cycle.
    pub fn dmc_halt_pulse(&self) -> bool {
        self.dmc.halt_pulse
    }

    /// Address of the claimed fetch. It stays stable until completion.
    pub fn dmc_dma_address(&self) -> u16 {
        self.dmc.dma_address()
    }

    /// Deliver the byte on the DMA read cycle, after clocking that cycle.
    pub fn dmc_dma_complete(&mut self, value: u8) {
        self.settle();
        self.dmc.complete(value);
    }

    /// Instantaneous unfiltered mono DAC level. The algebraic form below
    /// also covers zero input. See <https://www.nesdev.org/wiki/APU_Mixer>.
    #[inline]
    pub fn output(&self) -> f32 {
        if self.mix_stale.replace(false) {
            self.mix()
        } else {
            self.mix_cache.get().1
        }
    }

    fn mix(&self) -> f32 {
        let p = u32::from(self.pulse[0].output() + self.pulse[1].output());
        let t = u32::from(self.triangle.output());
        let n = u32::from(self.noise.output());
        let d = u32::from(self.dmc.level);
        let key = p | t << 5 | n << 9 | d << 13;
        let (last, value) = self.mix_cache.get();
        if key == last {
            return value;
        }
        let pulses = p as f32;
        let tnd = t as f32 / 8227.0 + n as f32 / 12241.0 + d as f32 / 22638.0;
        let out = 95.88 * pulses / (8128.0 + 100.0 * pulses) + 159.79 * tnd / (1.0 + 100.0 * tnd);
        self.mix_cache.set((key, out));
        out
    }
}
