//! The PPU address/data bus (cartridge side) and palette RAM.

use nes_cart::Mapper;

use super::{Ppu, MASK_GREYSCALE};

impl Ppu {
    /// Tell the cartridge about a new address, if it cares.
    #[inline]
    pub(super) fn notify(&self, cart: &mut dyn Mapper, addr: u16) {
        if self.cart_watches_bus {
            cart.ppu_bus_address(addr);
        }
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
