//! The CPU's memory map: which device answers at which address, and what is
//! left on the data bus when none does.

use super::Nes;
use crate::controller::InputDevice;

impl Nes {
    /// Memory map read (no clocking).
    pub(crate) fn bus_read(&mut self, addr: u16) -> u8 {
        self.read_bus(addr, addr)
    }

    fn read_controller(&mut self, port: usize) -> u8 {
        self.catch_up_ppu(); // the Zapper looks at the screen
        // /OE stays asserted throughout contiguous reads of the port, including
        // a DMA get whose low five address bits select the same controller.
        let edge = self.last_ctrl_read[port] != self.cycle_count.wrapping_sub(1);
        let last = self.last_ctrl_value[port];
        let mut value = self.peripherals[port].read(&mut self.controllers[port], &self.ppu, edge, last);
        let mut lines = value;
        if self.famicom_paddle && self.device(1) == InputDevice::Vaus {
            if port == 1 {
                // The second pad stays connected.
                value |= if edge { self.controllers[1].read() } else { last & 1 };
                lines = value & 1;
            }
            lines |= self.peripherals[1].famicom_lines(port, value);
        }
        self.last_ctrl_value[port] = value;
        self.last_ctrl_read[port] = self.cycle_count;
        (self.open_bus & !self.peripherals[port].driven_lines()) | lines
    }

    // The external address belongs to the current bus master. The 2A03's
    // internal register select can still come from the halted CPU.
    pub(super) fn read_bus(&mut self, addr: u16, internal: u16) -> u8 {
        let floating = if matches!(internal, 0x4016 | 0x4017) {
            self.read_controller((internal & 1) as usize)
        } else {
            self.open_bus
        };
        let external = match addr {
            0x0000..=0x1FFF => self.ram[(addr & 0x7FF) as usize],
            0x2000..=0x3FFF => {
                self.catch_up_ppu();
                self.plan_again();
                self.ppu.read_register(addr, &mut *self.cart)
            }
            0x4000..=0x401F => floating,
            _ => self.cart.cpu_read(addr, floating),
        };
        self.open_bus = external;
        self.internal_bus = match internal {
            // APU status is internal. Its floating bit retains the 2A03's
            // last value, even if a simultaneous DMA read drives the pins.
            0x4015 => self.apu.read_status() | (self.internal_bus & 0x20),
            0x4016 | 0x4017 => {
                // DMA samples both drivers. Once the memory releases the bus,
                // the controller's driven bits are what the next read sees.
                self.open_bus = (external & 0xE0) | (floating & 0x1F);
                self.open_bus & external
            }
            _ => external,
        };
        self.internal_bus
    }

    /// Memory map write (no clocking).
    pub(crate) fn bus_write(&mut self, addr: u16, value: u8) {
        self.open_bus = value;
        self.internal_bus = value;
        match addr {
            0x0000..=0x1FFF => self.ram[(addr & 0x7FF) as usize] = value,
            0x2000..=0x3FFF => {
                self.catch_up_ppu();
                self.cart.snoop_cpu_write(addr, value);
                if !self.cart.owns_ppu_address(addr) {
                    self.ppu.write_register(addr, value, &mut *self.cart);
                    self.plan_again();
                }
            }
            0x4014 => {
                self.cart.snoop_cpu_write(addr, value);
                self.sprite_dma_transfer = true;
                self.sprite_dma_offset = value;
                self.need_halt = true;
            }
            0x4016 => {
                self.cart.snoop_cpu_write(addr, value);
                self.pending_strobe = Some(value);
            }
            0x4000..=0x4013 | 0x4015 | 0x4017 => {
                self.cart.snoop_cpu_write(addr, value);
                self.apu.write(addr, value);
                if self.apu.dmc_dma_pending() {
                    self.start_dmc_dma();
                }
            }
            0x4018..=0x401F => self.cart.snoop_cpu_write(addr, value),
            _ => {
                self.catch_up_ppu();
                self.cart.cpu_write(addr, value);
                if addr >= 0x8000 {
                    self.ask_board_again();
                }
            }
        }
    }

    /// Side-effect-free peek of the CPU address space (debugging / tests).
    pub fn peek(&self, addr: u16) -> u8 {
        match addr {
            0x0000..=0x1FFF => self.ram[(addr & 0x7FF) as usize],
            0x2000..=0x3FFF => self.ppu.peek_register(addr),
            0x4015 => self.apu.peek_status(),
            0x4000..=0x401F => self.open_bus,
            _ => self.cart.cpu_peek(addr),
        }
    }
}
