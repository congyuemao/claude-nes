//! OAM and DMC DMA, executed when the CPU is about to perform a read cycle.
//! Mirrors the behavior documented on nesdev ("DMA") and implemented by Mesen.

use super::{Nes, Region};

impl Nes {
    pub(super) fn start_dmc_dma(&mut self) {
        self.dmc_dma_running = true;
        self.need_dummy_read = true;
        self.need_halt = true;
    }

    /// Run any pending DMA before the CPU's read of `read_addr`.
    #[cold]
    pub(super) fn run_dma(&mut self, read_addr: u16) {
        let enable_internal_reg_reads = (read_addr & 0xFFE0) == 0x4000;
        let ntsc_input = self.region != Region::Pal;
        // Halt cycle: the CPU's read is repeated and discarded.
        self.start_cycle(true);
        if ntsc_input {
            self.bus_read(read_addr);
        }
        self.end_cycle(true);
        self.need_halt = false;

        let mut sprite_dma_counter: u16 = 0;
        let mut sprite_read_addr: u8 = 0;
        let mut read_value: u8 = 0;

        while self.dmc_dma_running || self.sprite_dma_transfer {
            let get_cycle = (self.cycle_count & 1) == 1;
            if get_cycle {
                if self.dmc_dma_running && !self.need_halt && !self.need_dummy_read {
                    self.dma_process_cycle();
                    let a = self.apu.dmc_dma_address();
                    read_value = self.dma_read(a, enable_internal_reg_reads);
                    self.end_cycle(true);
                    self.dmc_dma_running = false;
                    self.apu.dmc_dma_complete(read_value);
                } else if self.sprite_dma_transfer {
                    self.dma_process_cycle();
                    let a = (self.sprite_dma_offset as u16) << 8 | sprite_read_addr as u16;
                    read_value = self.dma_read(a, enable_internal_reg_reads);
                    self.end_cycle(true);
                    sprite_read_addr = sprite_read_addr.wrapping_add(1);
                    sprite_dma_counter += 1;
                } else {
                    // DMC DMA waiting for its halt/dummy cycle; nothing else to do.
                    self.dma_process_cycle();
                    if ntsc_input {
                        self.bus_read(read_addr);
                    }
                    self.end_cycle(true);
                }
            } else if self.sprite_dma_transfer && (sprite_dma_counter & 1) == 1 {
                // OAM DMA write cycle.
                self.dma_process_cycle();
                self.bus_write(0x2004, read_value);
                self.end_cycle(true);
                sprite_dma_counter += 1;
                if sprite_dma_counter == 0x200 {
                    self.sprite_dma_transfer = false;
                }
            } else {
                // Alignment cycle.
                self.dma_process_cycle();
                if ntsc_input {
                    self.bus_read(read_addr);
                }
                self.end_cycle(true);
            }
        }
    }

    #[inline]
    fn dma_process_cycle(&mut self) {
        // OAM DMA cycles double as the DMC DMA's halt / dummy cycles.
        if self.need_halt {
            self.need_halt = false;
        } else if self.need_dummy_read {
            self.need_dummy_read = false;
        }
        self.start_cycle(true);
    }

    fn dma_read(&mut self, addr: u16, enable_internal_reg_reads: bool) -> u8 {
        let internal = 0x4000 | (addr & 0x1F);
        let controller = matches!(internal, 0x4016 | 0x4017);
        let select = enable_internal_reg_reads && !(controller && self.region == Region::Pal);
        self.read_bus(addr, if select { internal } else { 0 })
    }
}
