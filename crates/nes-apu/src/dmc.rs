//! <https://www.nesdev.org/wiki/APU_DMC> and <https://www.nesdev.org/wiki/DMA>.

use crate::Region;

const NTSC: [u16; 16] = [
    428, 380, 340, 320, 286, 254, 226, 214, 190, 160, 142, 128, 106, 84, 72, 54,
];
const PAL: [u16; 16] = [
    398, 354, 316, 298, 276, 236, 210, 198, 176, 148, 132, 118, 98, 78, 66, 50,
];

#[derive(serde::Serialize, serde::Deserialize)]
struct Transfer {
    address: u16,
    cancelled: bool,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct Dmc {
    control: u8,
    start_address: u16,
    sample_length: u16,
    address: u16,
    remaining: u16,
    // Some(0) is ready to be polled. A polled request owns its address
    // until completion, including across a stop/restart during a failed halt.
    request_delay: Option<u8>,
    transfer: Option<Transfer>,
    active_at_get: bool,
    pub(crate) halt_pulse: bool,
    pub(crate) irq: bool,

    buffer: Option<u8>,
    // None between the output clock and the end of that cycle's register write.
    timer: Option<u16>,
    shift: u8,
    bits: u8,
    silent: bool,
    pub(crate) level: u8,
}

impl Dmc {
    pub(crate) fn new() -> Self {
        Self {
            control: 0,
            start_address: 0xc000,
            sample_length: 1,
            address: 0xc000,
            remaining: 0,
            request_delay: None,
            transfer: None,
            active_at_get: false,
            halt_pulse: false,
            irq: false,
            buffer: None,
            timer: Some(0),
            shift: 0,
            bits: 8,
            silent: true,
            level: 0,
        }
    }

    pub(crate) fn reset(&mut self) {
        self.timer = Some(0);
        self.address = self.start_address;
        self.remaining = 0;
        self.request_delay = None;
        self.transfer = None;
        self.active_at_get = false;
        self.halt_pulse = false;
        self.irq = false;
        self.buffer = None;
        self.shift = 0;
        self.silent = true;
        self.bits = 8;
        self.level &= 1;
    }

    pub(crate) fn write(&mut self, register: u16, value: u8) {
        match register {
            0 => {
                self.control = value;
                if value & 0x80 == 0 {
                    self.irq = false;
                }
            }
            1 => self.level = value & 0x7f,
            2 => self.start_address = 0xc000 | (u16::from(value) << 6),
            3 => self.sample_length = (u16::from(value) << 4) + 1,
            _ => unreachable!(),
        }
    }

    fn restart(&mut self) {
        self.address = self.start_address;
        self.remaining = self.sample_length;
    }

    pub(crate) fn active(&self) -> bool {
        self.remaining != 0
    }

    pub(crate) fn enable(&mut self, enabled: bool, get: bool) {
        self.irq = false;
        if !enabled {
            self.remaining = 0;
            self.request_delay = None;
            if let Some(transfer) = &mut self.transfer {
                transfer.cancelled = true;
            }
            // A $4015 stop leaves both the sample buffer and shifter playing.
        } else if !self.active() {
            self.restart();
            // Enabling the reader takes two APU cycles, even if the buffer
            // is still full and the shifter empties it during that delay.
            self.request_delay = Some(if get { 3 } else { 2 });
        }
    }

    pub(crate) fn poll(&mut self) -> bool {
        if self.request_delay != Some(0) || self.transfer.is_some() || self.buffer.is_some() {
            return false;
        }
        self.request_delay = None;
        self.transfer = Some(Transfer {
            address: self.address,
            cancelled: false,
        });
        true
    }

    pub(crate) fn dma_address(&self) -> u16 {
        self.transfer
            .as_ref()
            .map_or(self.address, |transfer| transfer.address)
    }

    pub(crate) fn complete(&mut self, value: u8) {
        let Some(transfer) = self.transfer.take() else {
            return;
        };
        if transfer.cancelled {
            return;
        }
        self.buffer = Some(value);
        self.address = transfer.address.wrapping_add(1) | 0x8000;
        self.remaining -= 1;
        if !self.active() {
            if self.control & 0x40 != 0 {
                self.restart();
            } else if self.control & 0x80 != 0 {
                self.irq = true;
            }
        }
    }

    pub(crate) fn plausible(&self) -> bool {
        // A fetch that still counts has a byte left to fetch, and so has a request for one.
        let fetching = self.transfer.as_ref().is_some_and(|transfer| !transfer.cancelled);
        let waiting = fetching || self.request_delay.is_some();
        self.level <= 127 && (1..=8).contains(&self.bits) && (self.active() || !waiting)
    }

    /// Get cycles before the output clock, or `None` while a request or a stop
    /// is being worked out: that takes notice of every cycle.
    pub(crate) fn quiet_ticks(&self) -> Option<u32> {
        let busy = self.request_delay.is_some() || self.halt_pulse || self.active_at_get != self.active();
        self.timer.filter(|_| !busy).map(u32::from)
    }

    /// Pass that many get cycles.
    pub(crate) fn skip(&mut self, gets: u32) {
        if let Some(timer) = &mut self.timer {
            *timer -= gets as u16;
        }
    }

    pub(crate) fn tick(&mut self, region: Region, get: bool) {
        if let Some(delay) = &mut self.request_delay {
            *delay = delay.saturating_sub(1);
        }
        self.halt_pulse = false;
        let was_active = self.active_at_get;
        if get {
            self.active_at_get = self.active();
        }
        let timer = self.timer.get_or_insert_with(|| {
            let periods = if region == Region::Pal { &PAL } else { &NTSC };
            periods[(self.control & 15) as usize] / 2 - 1
        });
        if !get {
            return;
        }
        if *timer != 0 {
            *timer -= 1;
            return;
        }
        // A $4010 write on the output clock supplies the new reload period.
        self.timer = None;
        if !self.silent {
            // Saturation skips the step entirely, preserving DAC bit zero.
            if self.shift & 1 != 0 {
                if self.level <= 125 {
                    self.level += 2;
                }
            } else if self.level >= 2 {
                self.level -= 2;
            }
        }
        self.shift >>= 1;
        self.bits -= 1;
        if self.bits == 0 {
            self.bits = 8;
            self.silent = self.buffer.is_none();
            if let Some(byte) = self.buffer.take() {
                self.shift = byte;
                if self.active() {
                    // Reload halt: PUT immediately after the transfer to the shifter.
                    self.request_delay.get_or_insert(0);
                } else {
                    // The reader enable was sampled one APU cycle earlier.
                    // A stop in that interval leaves a single RDY pulse.
                    self.halt_pulse = was_active;
                }
            }
        }
    }
}

#[test]
fn a_request_without_a_byte_to_fetch_is_not_plausible() {
    let mut dmc = Dmc::new();
    dmc.enable(true, false);
    assert!(dmc.request_delay.is_some() && dmc.plausible());
    dmc.remaining = 0;
    assert!(!dmc.plausible());
}
