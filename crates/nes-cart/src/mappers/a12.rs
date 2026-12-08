//! Qualify rising PPU A12 edges with elapsed CPU clocks.
#[derive(serde::Serialize, serde::Deserialize, Default)]
pub(super) struct A12 {
    high: bool,
    low_clocks: u8,
}
impl A12 {
    pub fn clock(&mut self) {
        if !self.high {
            self.low_clocks = self.low_clocks.saturating_add(1);
        }
    }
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
