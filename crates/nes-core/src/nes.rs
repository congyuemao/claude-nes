//! The console: CPU registers, memory map, master-clock timing, DMA and interrupt lines.
//!
//! Timing model (same idea as Mesen): a master clock counter. Every CPU bus access is one
//! CPU cycle split in two halves. The PPU is caught up to the master clock at both halves,
//! the APU and the cartridge are clocked once per CPU cycle at the start, and the interrupt
//! lines are sampled at the end of each cycle (so the 6502 "poll on the second-to-last
//! cycle" behavior falls out naturally).

use nes_cart::{Mapper, RomInfo, Timing};

use crate::apu::{Apu, AudioResampler};
use crate::controller::Controller;
use crate::ppu::Ppu;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Region {
    Ntsc,
    Pal,
    Dendy,
}

impl Region {
    pub fn from_timing(t: Timing) -> Region {
        match t {
            Timing::Pal => Region::Pal,
            Timing::Dendy => Region::Dendy,
            _ => Region::Ntsc,
        }
    }
    pub fn cpu_hz(self) -> f64 {
        match self {
            Region::Ntsc => crate::apu::NTSC_CPU_HZ,
            Region::Pal => crate::apu::PAL_CPU_HZ,
            Region::Dendy => crate::apu::DENDY_CPU_HZ,
        }
    }
    pub fn frame_rate(self) -> f64 {
        match self {
            Region::Ntsc => 60.098_813_897_4,
            Region::Pal | Region::Dendy => 50.006_978,
        }
    }
    pub(crate) fn apu_region(self) -> crate::apu::Region {
        match self {
            Region::Ntsc => crate::apu::Region::Ntsc,
            Region::Pal => crate::apu::Region::Pal,
            Region::Dendy => crate::apu::Region::Dendy,
        }
    }
}

/// Snapshot of CPU registers, used by tracing / nestest comparison.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CpuState {
    pub pc: u16,
    pub a: u8,
    pub x: u8,
    pub y: u8,
    pub p: u8,
    pub sp: u8,
    pub cycles: u64,
}

pub struct Nes {
    // ---- CPU registers
    pub a: u8,
    pub x: u8,
    pub y: u8,
    pub sp: u8,
    pub pc: u16,
    pub p: u8,

    // ---- interrupt state
    pub(crate) prev_nmi_line: bool,
    pub(crate) need_nmi: bool,
    pub(crate) prev_need_nmi: bool,
    pub(crate) run_irq: bool,
    pub(crate) prev_run_irq: bool,
    /// The CPU executed a JAM/KIL opcode and is halted.
    pub jammed: bool,
    pub(crate) base_addr: u16,

    // ---- DMA state
    pub(crate) need_halt: bool,
    pub(crate) need_dummy_read: bool,
    pub(crate) dmc_dma_running: bool,
    pub(crate) sprite_dma_transfer: bool,
    pub(crate) sprite_dma_offset: u8,

    // ---- timing
    pub master_clock: i64,
    /// CPU cycles since power-on.
    pub cycle_count: u64,
    start_clocks: i64,
    end_clocks: i64,
    ppu_offset: i64,

    // ---- devices
    pub ram: Vec<u8>,
    pub open_bus: u8,
    pub ppu: Ppu,
    pub apu: Apu,
    pub cart: Box<dyn Mapper>,
    pub controllers: [Controller; 2],
    last_ctrl_read: [u64; 2],
    last_ctrl_value: [u8; 2],
    pub region: Region,
    pub mapper_id: u16,
    pub submapper: u8,

    // ---- audio
    resampler: Option<AudioResampler>,
    audio_buf: Vec<f32>,
}

impl Nes {
    /// Build a console from a ROM image and power it on.
    pub fn from_rom(data: &[u8]) -> Result<Nes, String> {
        let (info, mapper) = nes_cart::load(data)?;
        Ok(Nes::new(&info, mapper))
    }

    pub fn new(info: &RomInfo, cart: Box<dyn Mapper>) -> Nes {
        let region = Region::from_timing(info.timing);
        let mut nes = Nes {
            a: 0,
            x: 0,
            y: 0,
            sp: 0xFD,
            pc: 0,
            p: 0x24,
            prev_nmi_line: false,
            need_nmi: false,
            prev_need_nmi: false,
            run_irq: false,
            prev_run_irq: false,
            jammed: false,
            base_addr: 0,
            need_halt: false,
            need_dummy_read: false,
            dmc_dma_running: false,
            sprite_dma_transfer: false,
            sprite_dma_offset: 0,
            master_clock: 0,
            cycle_count: 0,
            start_clocks: 6,
            end_clocks: 6,
            ppu_offset: 1,
            ram: vec![0u8; 0x800],
            open_bus: 0,
            ppu: Ppu::new(region),
            apu: Apu::new(region.apu_region()),
            cart,
            controllers: [Controller::default(), Controller::default()],
            last_ctrl_read: [u64::MAX - 1; 2],
            last_ctrl_value: [0; 2],
            region,
            mapper_id: info.mapper,
            submapper: info.submapper,
            resampler: None,
            audio_buf: Vec::new(),
        };
        nes.set_region(region);
        nes.power_on();
        nes
    }

    pub fn set_region(&mut self, region: Region) {
        self.region = region;
        let (s, e) = match region {
            Region::Ntsc => (6, 6),
            Region::Pal => (8, 8),
            Region::Dendy => (7, 8),
        };
        self.start_clocks = s;
        self.end_clocks = e;
        self.ppu.set_region(region);
        self.apu.set_region(region.apu_region());
        if let Some(r) = &mut self.resampler {
            r.set_input_rate(region.cpu_hz());
        }
    }

    fn power_on(&mut self) {
        self.a = 0;
        self.x = 0;
        self.y = 0;
        self.p = 0x24;
        self.sp = 0xFD;
        self.ram.iter_mut().for_each(|b| *b = 0);
        self.apu.reset(false);
        self.cart.reset(false);
        self.reset_sequence();
    }

    /// Press the reset button.
    pub fn reset(&mut self) {
        self.sp = self.sp.wrapping_sub(3);
        self.p |= crate::cpu::FLAG_I;
        self.jammed = false;
        self.need_nmi = false;
        self.prev_need_nmi = false;
        self.sprite_dma_transfer = false;
        self.dmc_dma_running = false;
        self.need_halt = false;
        self.need_dummy_read = false;
        self.apu.reset(true);
        self.ppu.reset();
        self.cart.reset(true);
        self.reset_sequence();
    }

    fn reset_sequence(&mut self) {
        // Read the reset vector without clocking anything, then spend the reset cycles.
        let lo = self.bus_read(0xFFFC) as u16;
        let hi = self.bus_read(0xFFFD) as u16;
        self.pc = (hi << 8) | lo;
        self.cycle_count = u64::MAX; // first increment makes it 0
        for _ in 0..8 {
            self.start_cycle(true);
            self.end_cycle(true);
        }
    }

    // ================================================================== cycle timing

    #[inline]
    pub(crate) fn start_cycle(&mut self, for_read: bool) {
        self.master_clock += if for_read { self.start_clocks - 1 } else { self.start_clocks + 1 };
        self.cycle_count = self.cycle_count.wrapping_add(1);
        self.ppu.run_until(self.master_clock - self.ppu_offset, &mut *self.cart);
        self.apu.clock();
        if self.apu.dmc_dma_pending() {
            self.start_dmc_dma();
        }
        self.cart.cpu_clock();
        if let Some(r) = &mut self.resampler {
            r.push(self.apu.output() + self.cart.audio_output());
        }
    }

    #[inline]
    pub(crate) fn end_cycle(&mut self, for_read: bool) {
        self.master_clock += if for_read { self.end_clocks + 1 } else { self.end_clocks - 1 };
        self.ppu.run_until(self.master_clock - self.ppu_offset, &mut *self.cart);

        // NMI: edge detector sampled during phi2 of each cycle.
        self.prev_need_nmi = self.need_nmi;
        let nmi_line = self.ppu.nmi_output();
        if !self.prev_nmi_line && nmi_line {
            self.need_nmi = true;
        }
        self.prev_nmi_line = nmi_line;

        // IRQ: level sampled; what matters is the state at the end of the second-to-last cycle.
        self.prev_run_irq = self.run_irq;
        self.run_irq = (self.apu.irq() || self.cart.irq()) && (self.p & crate::cpu::FLAG_I) == 0;
    }

    fn start_dmc_dma(&mut self) {
        self.dmc_dma_running = true;
        self.need_dummy_read = true;
        self.need_halt = true;
    }

    // ================================================================== CPU-visible access

    /// One CPU read cycle (with DMA hijacking and full device clocking).
    #[inline]
    pub(crate) fn read(&mut self, addr: u16) -> u8 {
        self.process_pending_dma(addr);
        self.start_cycle(true);
        let v = self.bus_read(addr);
        self.end_cycle(true);
        v
    }

    /// One CPU write cycle.
    #[inline]
    pub(crate) fn write(&mut self, addr: u16, value: u8) {
        self.start_cycle(false);
        self.bus_write(addr, value);
        self.end_cycle(false);
    }

    /// Memory map read (no clocking).
    pub(crate) fn bus_read(&mut self, addr: u16) -> u8 {
        let v = match addr {
            0x0000..=0x1FFF => self.ram[(addr & 0x7FF) as usize],
            0x2000..=0x3FFF => self.ppu.read_register(addr, &mut *self.cart),
            0x4015 => {
                // Internal to the 2A03: does not drive the external data bus.
                return (self.apu.read_status() & !0x20) | (self.open_bus & 0x20);
            }
            0x4016 | 0x4017 => {
                // Back-to-back reads of the same port (e.g. DMA halt/dummy cycles) keep the
                // controller's /OE asserted, so the shift register is clocked only once.
                let port = (addr & 1) as usize;
                let bit = if self.last_ctrl_read[port] == self.cycle_count.wrapping_sub(1) {
                    self.last_ctrl_value[port]
                } else {
                    self.controllers[port].read()
                };
                self.last_ctrl_read[port] = self.cycle_count;
                self.last_ctrl_value[port] = bit;
                (self.open_bus & 0xE0) | bit
            }
            0x4000..=0x401F => self.open_bus,
            _ => self.cart.cpu_read(addr, self.open_bus),
        };
        self.open_bus = v;
        v
    }

    /// Memory map write (no clocking).
    pub(crate) fn bus_write(&mut self, addr: u16, value: u8) {
        self.open_bus = value;
        match addr {
            0x0000..=0x1FFF => self.ram[(addr & 0x7FF) as usize] = value,
            0x2000..=0x3FFF => {
                self.cart.snoop_cpu_write(addr, value);
                self.ppu.write_register(addr, value, &mut *self.cart);
            }
            0x4014 => {
                self.cart.snoop_cpu_write(addr, value);
                self.sprite_dma_transfer = true;
                self.sprite_dma_offset = value;
                self.need_halt = true;
            }
            0x4016 => {
                self.cart.snoop_cpu_write(addr, value);
                self.controllers[0].write_strobe(value);
                self.controllers[1].write_strobe(value);
            }
            0x4000..=0x4013 | 0x4015 | 0x4017 => {
                self.cart.snoop_cpu_write(addr, value);
                self.apu.write(addr, value);
                if self.apu.dmc_dma_pending() {
                    self.start_dmc_dma();
                }
            }
            0x4018..=0x401F => self.cart.snoop_cpu_write(addr, value),
            _ => self.cart.cpu_write(addr, value),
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

    // ================================================================== DMA

    /// OAM / DMC DMA, executed when the CPU is about to perform a read cycle.
    /// Mirrors the behavior documented on nesdev ("DMA") and implemented by Mesen.
    fn process_pending_dma(&mut self, read_addr: u16) {
        if !self.need_halt {
            return;
        }
        let mut prev_read_addr = read_addr;
        let enable_internal_reg_reads = (read_addr & 0xFFE0) == 0x4000;
        let ntsc_input = self.region != Region::Pal;
        let mut skip_first_input_clock = false;
        if enable_internal_reg_reads
            && self.dmc_dma_running
            && (read_addr == 0x4016 || read_addr == 0x4017)
        {
            let dmc_addr = self.apu.dmc_dma_address();
            if (dmc_addr & 0x1F) == (read_addr & 0x1F) {
                skip_first_input_clock = true;
            }
        }

        // Halt cycle: the CPU's read is repeated and discarded.
        self.start_cycle(true);
        if ntsc_input && !skip_first_input_clock {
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
                    read_value =
                        self.dma_read(a, &mut prev_read_addr, enable_internal_reg_reads, ntsc_input);
                    self.end_cycle(true);
                    self.dmc_dma_running = false;
                    self.apu.dmc_dma_complete(read_value);
                } else if self.sprite_dma_transfer {
                    self.dma_process_cycle();
                    let a = (self.sprite_dma_offset as u16) << 8 | sprite_read_addr as u16;
                    read_value =
                        self.dma_read(a, &mut prev_read_addr, enable_internal_reg_reads, ntsc_input);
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

    fn dma_read(
        &mut self,
        addr: u16,
        prev_read_addr: &mut u16,
        enable_internal_reg_reads: bool,
        ntsc_input: bool,
    ) -> u8 {
        if !enable_internal_reg_reads {
            let v = if (0x4000..=0x401F).contains(&addr) {
                self.open_bus
            } else {
                self.bus_read(addr)
            };
            *prev_read_addr = addr;
            return v;
        }
        // The CPU was halted while reading $4000-$401F: the 2A03's internal registers respond
        // to the DMA's address (bits 0-4) at the same time as the external bus.
        let internal = 0x4000 | (addr & 0x1F);
        let same = internal == addr;
        let v = match internal {
            0x4015 => {
                let v = self.bus_read(internal);
                if !same {
                    self.bus_read(addr);
                }
                v
            }
            0x4016 | 0x4017 => {
                let mut v = if self.region == Region::Pal || (ntsc_input && *prev_read_addr == internal) {
                    self.open_bus
                } else {
                    self.bus_read(internal)
                };
                if !same {
                    let ob_mask = 0xE0u8;
                    let ext = self.bus_read(addr);
                    v = (ext & ob_mask) | ((v & !ob_mask) & (ext & !ob_mask));
                }
                v
            }
            _ => self.bus_read(addr),
        };
        *prev_read_addr = internal;
        v
    }

    // ================================================================== running

    pub fn cpu_state(&self) -> CpuState {
        CpuState { pc: self.pc, a: self.a, x: self.x, y: self.y, p: self.p, sp: self.sp, cycles: self.cycle_count }
    }

    /// Execute one instruction (plus an interrupt sequence if one is pending afterwards).
    pub fn step(&mut self) {
        if self.jammed {
            self.start_cycle(true);
            self.end_cycle(true);
            return;
        }
        let opcode = self.read_pc();
        self.execute(opcode);
        if self.prev_run_irq || self.prev_need_nmi {
            self.interrupt();
        }
    }

    /// Run until the PPU finishes the current frame.
    pub fn run_frame(&mut self) {
        let f = self.ppu.frame_count;
        // Safety valve: a frame is ~29780 CPU cycles; never spin forever.
        let limit = self.cycle_count + 200_000;
        while self.ppu.frame_count == f && self.cycle_count < limit {
            self.step();
        }
    }

    /// Run a number of CPU cycles (at instruction granularity).
    pub fn run_cycles(&mut self, cycles: u64) {
        let end = self.cycle_count + cycles;
        while self.cycle_count < end {
            self.step();
        }
    }

    /// 256x240 frame of 9-bit color indices (6-bit palette index | emphasis << 6).
    pub fn frame_buffer(&self) -> &[u16] {
        self.ppu.frame_buffer()
    }

    pub fn set_buttons(&mut self, port: usize, buttons: u8) {
        self.controllers[port & 1].buttons = buttons;
    }

    // ================================================================== audio

    pub fn enable_audio(&mut self, sample_rate: u32) {
        self.resampler = Some(AudioResampler::new(self.region.cpu_hz(), sample_rate));
    }

    /// Move generated audio samples (mono f32) into `out`.
    pub fn take_audio(&mut self, out: &mut Vec<f32>) {
        if let Some(r) = &mut self.resampler {
            r.drain(&mut self.audio_buf);
        }
        out.append(&mut self.audio_buf);
    }

    // ================================================================== battery

    pub fn battery_ram(&self) -> Option<&[u8]> {
        self.cart.battery_ram()
    }
    pub fn load_battery_ram(&mut self, data: &[u8]) {
        self.cart.load_battery_ram(data)
    }
}
