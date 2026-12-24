//! Frame sequencer times are CPU cycles from the effective $4017 reset.
//! See <https://www.nesdev.org/wiki/APU_Frame_Counter> and blargg's
//! apu_test/source/{4-jitter,5-len_timing,6-irq_flag_timing}.s.

use crate::Region;

struct Steps {
    first: u16,
    second: u16,
    third: u16,
    fourth: u16,
    fifth: u16,
}

impl Steps {
    fn for_region(region: Region) -> &'static Self {
        if region == Region::Pal {
            &Self {
                first: 8313,
                second: 16627,
                third: 24939,
                fourth: 33253,
                fifth: 41565,
            }
        } else {
            &Self {
                first: 7457,
                second: 14913,
                third: 22371,
                fourth: 29829,
                fifth: 37281,
            }
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Clocks {
    pub(crate) quarter: bool,
    pub(crate) half: bool,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct FrameCounter {
    // Position to process on the NEXT CPU clock. The extra cycle following
    // the last step doubles as cycle zero of the next sequence.
    next: u16,
    five_step: bool,
    register: u8,
    delay: u8,
    // The interrupt output and the bit sampled by $4015 have different timing.
    pub(crate) irq: bool,
    pub(crate) status_flag: bool,
    irq_set_now: bool,
    clear_on_get: bool,
    previous: Clocks,
}

impl FrameCounter {
    pub(crate) fn new() -> Self {
        Self {
            next: 0,
            five_step: false,
            register: 0,
            delay: 0,
            irq: false,
            status_flag: false,
            irq_set_now: false,
            clear_on_get: false,
            previous: Clocks::default(),
        }
    }

    pub(crate) fn write(&mut self, value: u8, get: bool) {
        self.register = value;
        self.delay = if get { 4 } else { 3 };
        // IRQ inhibit is on the write strobe, ahead of the sequencer reset.
        if value & 0x40 != 0 {
            self.irq = false;
            self.irq_set_now = false;
            self.status_flag = false;
            self.clear_on_get = false;
        }
    }

    pub(crate) fn acknowledge(&mut self) {
        // The status latch sees the read acknowledgement on the next get.
        self.clear_on_get = true;
        if !self.irq_set_now {
            self.irq = false;
        }
    }

    pub(crate) fn reset(&mut self, next_is_get: bool) -> Clocks {
        let register = self.register;
        *self = Self::new();
        self.register = register;
        self.five_step = register & 0x80 != 0;
        self.next = u16::from(!next_is_get);
        Clocks {
            quarter: self.five_step,
            half: self.five_step,
        }
    }

    pub(crate) fn set_region(&mut self, region: Region) {
        let steps = Steps::for_region(region);
        let period = if self.five_step {
            steps.fifth
        } else {
            steps.fourth
        } + 1;
        if self.next > period {
            self.next %= period;
        }
    }

    /// The last step of the sequence.
    fn end(&self, region: Region) -> u16 {
        let steps = Steps::for_region(region);
        if self.five_step {
            steps.fifth
        } else {
            steps.fourth
        }
    }

    pub(crate) fn plausible(&self, region: Region) -> bool {
        self.next <= self.end(region) + 1 && self.delay <= 4
    }

    /// Cycles before the next step, or none while a write, a read or the last
    /// step is still taking effect.
    pub(crate) fn quiet_cycles(&self, region: Region) -> u32 {
        if self.delay != 0 || self.clear_on_get || self.irq_set_now || self.previous != Clocks::default() {
            return 0;
        }
        let steps = Steps::for_region(region);
        let end = self.end(region);
        [steps.first, steps.second, steps.third, end - 1]
            .into_iter()
            .find(|&step| step >= self.next)
            .map_or(0, |step| (step - self.next).into())
    }

    pub(crate) fn skip(&mut self, cycles: u32) {
        self.next += cycles as u16;
    }

    pub(crate) fn tick(&mut self, region: Region, get: bool) -> Clocks {
        let steps = Steps::for_region(region);
        let end = self.end(region);
        let phase = self.next;
        self.next = if phase == end + 1 { 1 } else { phase + 1 };

        if get && self.clear_on_get {
            self.irq = false;
            self.status_flag = false;
            self.clear_on_get = false;
        }
        let final_step = !self.five_step && (end - 1..=end + 1).contains(&phase);
        self.irq_set_now = final_step && self.register & 0x40 == 0;
        self.irq |= self.irq_set_now;
        if final_step {
            // Inhibit masks the interrupt output, but the first two strobes
            // still appear on the status bus. The third latches the result.
            self.status_flag = phase <= end || self.irq_set_now;
        }

        let half = phase == steps.second || phase == end;
        let mut clocks = Clocks {
            quarter: half || phase == steps.first || phase == steps.third,
            half,
        };
        if self.delay != 0 {
            self.delay -= 1;
            if self.delay == 0 {
                self.five_step = self.register & 0x80 != 0;
                self.next = 1;
                if self.five_step {
                    // Overlapping strobes are one rising edge to each unit.
                    clocks.quarter |= !self.previous.quarter;
                    clocks.half |= !self.previous.half;
                }
            }
        }
        self.previous = clocks;
        clocks
    }
}

/// Past the end of its sequence the counter would run on to 65535.
#[test]
fn a_counter_past_the_end_of_its_sequence_is_not_plausible() {
    for region in [Region::Ntsc, Region::Pal] {
        for five_step in [false, true] {
            let mut frame = FrameCounter { five_step, ..FrameCounter::new() };
            for _ in 0..90_000 {
                assert!(frame.plausible(region));
                frame.tick(region, false);
            }
            frame.next = frame.end(region) + 2;
            assert!(!frame.plausible(region));
        }
    }
}
