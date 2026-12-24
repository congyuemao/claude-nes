//! Qualify rising PPU A12 edges with elapsed CPU clocks: the M2 filter of
//! MMC3-style scanline counters.

/// MMC3 boards count a rise only after A12 has been low across at least 4
/// CPU-cycle starts (more than ~10 PPU dots). The 8-9 dot low gap of the
/// nametable fetches between two `$1000` background pattern fetches (dots
/// 337..4) must not clock the counter (mmc3_test_2 4-scanline_timing).
pub(super) const MMC3_MIN_LOW_CLOCKS: u8 = 4;

#[derive(serde::Serialize, serde::Deserialize, Default)]
pub(super) struct A12 {
    high: bool,
    low_clocks: u8,
}

impl A12 {
    /// A line that has been low for long.
    pub fn idle() -> Self {
        Self { high: false, low_clocks: u8::MAX }
    }

    /// Somebody has been passing PPU addresses to `address`: otherwise only
    /// `clock` runs, and the count soon stays at its limit.
    pub fn in_use(&self) -> bool {
        self.high || self.low_clocks < u8::MAX
    }

    /// Once per CPU cycle.
    pub fn clock(&mut self) {
        self.clock_many(1);
    }

    pub fn clock_many(&mut self, count: u32) {
        if !self.high {
            self.low_clocks = (u32::from(self.low_clocks) + count).min(u8::MAX.into()) as u8;
        }
    }
    /// The PPU put `a` on its bus. True for a rise after at least `min_low`
    /// low CPU clocks.
    pub fn address(&mut self, a: u16, min_low: u8) -> bool {
        let high = a & 0x1000 != 0;
        let rise = high && !self.high && self.low_clocks >= min_low;
        self.high = high;
        if high {
            self.low_clocks = 0;
        }
        rise
    }
}
