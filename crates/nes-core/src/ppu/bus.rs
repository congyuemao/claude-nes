//! The PPU address/data bus (cartridge side) and palette RAM.

use nes_cart::Mapper;

use super::{Ppu, MASK_GREYSCALE};

/// Which addresses the cartridge is told about.
#[derive(Clone, Copy, Default)]
pub(super) enum Listener {
    Nothing,
    #[default]
    Everything,
    /// Changes of A12, and the CPU clocks before each (`PpuSync::A12Counter`).
    A12(A12Watch),
}

#[derive(Clone, Copy)]
pub(super) struct A12Watch {
    /// The last level passed on, if any.
    level: Option<u16>,
    /// When the next `cpu_clock` is due: after the dots up to this one.
    next_cpu_clock: i64,
    /// Master clocks per CPU cycle.
    cpu_cycle: i64,
}

impl A12Watch {
    fn deliver_clocks(&mut self, cart: &mut dyn Mapper, before: i64) {
        if self.next_cpu_clock < before {
            let clocks = (before - self.next_cpu_clock + self.cpu_cycle - 1) / self.cpu_cycle;
            self.next_cpu_clock += clocks * self.cpu_cycle;
            cart.cpu_clocks(clocks as u32);
        }
    }
}

impl Ppu {
    /// Choose what the cartridge hears of the bus.
    pub(crate) fn listen(&mut self, everything: bool) {
        self.listener = if everything { Listener::Everything } else { Listener::Nothing };
    }

    /// Report only A12 and deliver the board's CPU clocks as well, the next
    /// one after the dots up to `next_cpu_clock`.
    pub(crate) fn listen_to_a12(&mut self, next_cpu_clock: i64, cpu_cycle: i64) {
        self.listener = Listener::A12(A12Watch { level: None, next_cpu_clock, cpu_cycle });
    }

    /// Hand over the CPU clocks due before `now`, if that is the PPU's job.
    #[inline]
    pub(crate) fn deliver_cpu_clocks(&mut self, cart: &mut dyn Mapper, now: i64) {
        if let Listener::A12(watch) = &mut self.listener {
            watch.deliver_clocks(cart, now);
        }
    }

    /// Tell the cartridge about a new address, if it cares.
    #[inline]
    pub(super) fn notify(&mut self, cart: &mut dyn Mapper, addr: u16) {
        if self.has_listener() {
            self.notify_at(cart, addr, self.master_clock);
        }
    }

    #[inline]
    pub(super) fn has_listener(&self) -> bool {
        !matches!(self.listener, Listener::Nothing)
    }

    /// `notify` for the dot at `now`.
    #[inline(never)]
    pub(super) fn notify_at(&mut self, cart: &mut dyn Mapper, addr: u16, now: i64) {
        if let Listener::A12(watch) = &mut self.listener {
            if watch.level == Some(addr & 0x1000) {
                return;
            }
            watch.level = Some(addr & 0x1000);
            watch.deliver_clocks(cart, now);
        }
        cart.ppu_bus_address(addr);
    }

    #[inline]
    pub(super) fn fetch(&mut self, cart: &mut dyn Mapper, addr: u16) -> u8 {
        let a = addr & 0x3FFF;
        self.notify(cart, a);
        cart.ppu_read(a)
    }

    /// First dot: the external latch holds AD0-7. Second dot: memory drives
    /// those pins with data, while A8-13 still come directly from the PPU.
    pub(super) fn render_bus(&mut self, cart: &mut dyn Mapper, addr: u16, latch: bool) -> u8 {
        if latch {
            if self.read_pipeline & 1 == 0 {
                self.bus_addr = addr;
                self.notify(cart, addr);
                return self.bus_data;
            }
            // Simultaneous ALE and /RD: the previous data is still on AD0-7
            // as the latch opens. Use that value for the digital bus model.
            self.bus_addr = (addr & 0x3F00) | self.bus_data as u16;
            self.notify(cart, self.bus_addr);
        } else {
            let address = (addr & 0x3F00) | (self.bus_addr & 0xFF);
            if address != self.bus_addr {
                self.bus_addr = address;
                self.notify(cart, address);
            }
        }
        self.bus_data = cart.ppu_read(self.bus_addr);
        if self.read_pipeline & 4 != 0 {
            // The CPU read sequencer can also open the latch during a render read.
            self.bus_addr = (self.bus_addr & 0x3F00) | self.bus_data as u16;
        }
        self.bus_data
    }

    #[inline]
    pub(super) fn palette_index(addr: u16) -> usize {
        let mut a = (addr & 0x1F) as usize;
        if a >= 0x10 && a & 3 == 0 {
            a -= 0x10;
        }
        a
    }

    #[inline]
    pub(super) fn read_palette(&self, addr: u16) -> u8 {
        let v = self.palette[Self::palette_index(addr)];
        if self.mask & MASK_GREYSCALE != 0 {
            v & 0x30
        } else {
            v & 0x3F
        }
    }
}
