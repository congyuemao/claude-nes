//! The console: CPU registers, memory map, master-clock timing, DMA and interrupt lines.
//!
//! Timing model (same idea as Mesen): a master clock counter. Every CPU bus access is one
//! CPU cycle split in two halves. The PPU is caught up to the master clock at both halves,
//! the APU and the cartridge are clocked once per CPU cycle at the start, and the interrupt
//! lines are sampled at the end of each cycle (so the 6502 "poll on the second-to-last
//! cycle" behavior falls out naturally).

use bincode::Options;
use nes_cart::{Mapper, RomInfo, Timing};

use crate::apu::{Apu, AudioResampler};
use crate::controller::{Controller, InputDevice, Peripheral};
use crate::ppu::Ppu;

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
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

// Keep registers and devices directly on Nes. Both wire representations come from
// this field list so a new emulation field participates in save and load together.
macro_rules! define_console {
    ($( $(#[$attr:meta])* $vis:vis $field:ident: $ty:ty, )*) => {
        pub struct Nes {
            $( $(#[$attr])* $vis $field: $ty, )*
            pub cart: Box<dyn Mapper>,
            rom_crc32: u32,
            // The cart's BIOS hook address (FDS disk header check).
            bios_hook: Option<u16>,
            // The header named the TV system (NES 2.0, or the iNES PAL bit).
            header_region: bool,
            resampler: Option<AudioResampler>,
            audio_buf: Vec<f32>,
        }

        #[derive(serde::Serialize)]
        struct MachineRef<'a> { $( $field: &'a $ty, )* }

        #[derive(serde::Deserialize)]
        struct MachineState { $( $field: $ty, )* }

        impl Nes {
            fn machine_ref(&self) -> MachineRef<'_> {
                MachineRef { $( $field: &self.$field, )* }
            }

            fn install_machine(&mut self, state: MachineState) {
                $( self.$field = state.$field; )*
            }
        }
    };
}

define_console! {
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
    internal_bus: u8,
    pub ppu: Ppu,
    pub apu: Apu,
    pub controllers: [Controller; 2],
    peripherals: [Peripheral; 2],
    pending_strobe: Option<u8>,
    last_ctrl_read: [u64; 2],
    last_ctrl_value: [u8; 2],
    pub region: Region,
    pub mapper_id: u16,
    pub submapper: u8,
}

const STATE_VERSION: u32 = 3;

fn checksum(bytes: &[u8]) -> u32 {
    let mut crc = nes_cart::rom::Crc32::new();
    crc.update(bytes);
    crc.finish()
}

impl Nes {
    /// CNES, little-endian version and ROM CRC, followed by a bincode payload
    /// (machine, mapper bytes, optional audio history), the framebuffer's NTSC
    /// line phases, and CRC32 of the preceding payload.
    pub fn save_state(&self) -> Vec<u8> {
        let mut data = Vec::new();
        data.extend_from_slice(b"CNES");
        data.extend_from_slice(&STATE_VERSION.to_le_bytes());
        data.extend_from_slice(&self.rom_crc32.to_le_bytes());
        let mapper = self.cart.save_state();
        let audio = self.resampler.as_ref().map(AudioResampler::history);
        bincode::serialize_into(&mut data, &(self.machine_ref(), mapper, audio))
            .expect("serialize NES");
        data.extend_from_slice(self.ppu.ntsc_line_phases());
        data.extend_from_slice(&checksum(&data[12..]).to_le_bytes());
        data
    }

    pub fn load_state(&mut self, data: &[u8]) -> Result<(), String> {
        if data.len() < 12 || &data[..4] != b"CNES" {
            return Err("Invalid CNES save-state header".into());
        }
        let version = u32::from_le_bytes(data[4..8].try_into().unwrap());
        if version != 2 && version != STATE_VERSION {
            return Err(format!(
                "Unsupported save-state version {version} (expected {STATE_VERSION})"
            ));
        }
        let crc = u32::from_le_bytes(data[8..12].try_into().unwrap());
        if crc != self.rom_crc32 {
            return Err(format!(
                "State belongs to a different ROM ({crc:08X}, expected {:08X})",
                self.rom_crc32
            ));
        }
        let body = &data[12..];
        let end = body.len().checked_sub(4).ok_or("Truncated save state")?;
        let (payload, trailer) = body.split_at(end);
        if trailer != checksum(payload).to_le_bytes() {
            return Err("Save-state checksum mismatch or truncated payload".into());
        }

        let (payload, phases) = if version == 2 {
            (payload, None)
        } else {
            let end = payload.len().checked_sub(crate::HEIGHT).ok_or("Truncated NTSC line phases")?;
            let (machine, phases) = payload.split_at(end);
            if phases.iter().any(|&phase| phase >= 12) {
                return Err("Invalid NTSC line phase".into());
            }
            (machine, Some(phases))
        };
        let (mut machine, mapper, audio): (MachineState, &[u8], Option<crate::apu::AudioHistory>) =
            bincode::DefaultOptions::new()
                .with_fixint_encoding()
                .with_limit(payload.len() as u64)
                .deserialize(payload)
                .map_err(|e| format!("Invalid save-state payload: {e}"))?;
        if machine.mapper_id != self.mapper_id
            || machine.submapper != self.submapper
            || machine.ram.len() != 0x800
            || machine.ppu.frame_buffer().len() != crate::WIDTH * crate::HEIGHT
        {
            return Err("Incompatible console memory or mapper configuration".into());
        }
        if let Some(phases) = phases {
            machine.ppu.line_phases.copy_from_slice(phases);
        } else {
            machine.ppu.recover_v2_line_phases();
        }
        machine.ppu.guess_previous_line_phases();
        // The mapper also decodes into a temporary. Nothing after this call can fail.
        self.cart.load_state(mapper)?;
        if let Some(r) = &mut self.resampler {
            r.restore_history(machine.region.cpu_hz(), audio);
        }
        self.audio_buf.clear();
        self.install_machine(machine);
        Ok(())
    }

    pub fn rom_crc32(&self) -> u32 {
        self.rom_crc32
    }

    /// Build a console from a ROM image and power it on.
    pub fn from_rom(data: &[u8]) -> Result<Nes, String> {
        let (info, mapper) = nes_cart::load(data)?;
        Ok(Nes::new(&info, mapper))
    }

    /// Build a Famicom with the Disk System: `image` is an `.fds` file,
    /// `bios` the 8 KiB RAM adapter BIOS (disksys.rom).
    pub fn from_disk(image: &[u8], bios: &[u8]) -> Result<Nes, String> {
        let (info, mapper) = nes_cart::fds::load(image, bios)?;
        Ok(Nes::new(&info, mapper))
    }

    /// iNES 1.0 headers rarely say whether a game was made for PAL. Like
    /// FCEUX, take a European-only tag in the file name ("(E)", "(Europe)",
    /// "(PAL)") as PAL when the header is silent. Call before running.
    pub fn apply_name_region(&mut self, file_name: &str) {
        if !self.header_region && crate::name_suggests_pal(file_name) && self.region == Region::Ntsc {
            self.set_region(Region::Pal);
            self.power_on();
        }
    }

    /// FDS sides (0 for a cartridge).
    pub fn disk_sides(&self) -> usize {
        self.cart.disk_sides()
    }

    /// The FDS side in the drive (or on its way in).
    pub fn disk_inserted(&self) -> Option<usize> {
        self.cart.disk_inserted()
    }

    /// Eject the disk and insert `side` (`None`: leave it out).
    pub fn insert_disk(&mut self, side: Option<usize>) {
        self.cart.insert_disk(side)
    }

    /// Swap FDS sides automatically when a game asks for another (default on).
    pub fn set_auto_disk(&mut self, on: bool) {
        self.cart.set_auto_disk(on)
    }

    fn run_bios_hook(&mut self) {
        // The FDS BIOS check takes a pointer to the expected header in $00/$01.
        let at = u16::from_le_bytes([self.ram[0], self.ram[1]]);
        let request = std::array::from_fn(|i| self.peek(at.wrapping_add(i as u16)));
        self.cart.bios_hook(&request);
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
            internal_bus: 0,
            ppu: Ppu::new(region),
            apu: Apu::new(region.apu_region()),
            controllers: [Controller::default(), Controller::default()],
            peripherals: Default::default(),
            pending_strobe: None,
            last_ctrl_read: [u64::MAX - 1; 2],
            last_ctrl_value: [0; 2],
            region,
            mapper_id: info.mapper,
            submapper: info.submapper,
            bios_hook: cart.bios_hook_address(),
            header_region: info.nes2 || info.timing != nes_cart::Timing::Ntsc,
            cart,
            rom_crc32: info.crc32,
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
        // The 2A03 transfers its $4016 output latch to the pins when a put cycle begins.
        if self.cycle_count & 1 != 0 {
            if let Some(value) = self.pending_strobe.take() {
                for (controller, peripheral) in self.controllers.iter_mut().zip(&mut self.peripherals) {
                    peripheral.write_strobe(value, controller.strobe);
                    controller.write_strobe(value);
                }
            }
        }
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
        self.read_bus(addr, addr)
    }

    fn read_controller(&mut self, port: usize) -> u8 {
        // /OE stays asserted throughout contiguous reads of the port, including
        // a DMA get whose low five address bits select the same controller.
        let edge = self.last_ctrl_read[port] != self.cycle_count.wrapping_sub(1);
        self.last_ctrl_value[port] = self.peripherals[port].read(
            &mut self.controllers[port], &self.ppu, edge, self.last_ctrl_value[port],
        );
        self.last_ctrl_read[port] = self.cycle_count;
        (self.open_bus & 0xE0) | self.last_ctrl_value[port]
    }

    // The external address belongs to the current bus master. The 2A03's
    // internal register select can still come from the halted CPU.
    fn read_bus(&mut self, addr: u16, internal: u16) -> u8 {
        let floating = if matches!(internal, 0x4016 | 0x4017) {
            self.read_controller((internal & 1) as usize)
        } else {
            self.open_bus
        };
        let external = match addr {
            0x0000..=0x1FFF => self.ram[(addr & 0x7FF) as usize],
            0x2000..=0x3FFF => self.ppu.read_register(addr, &mut *self.cart),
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
                self.cart.snoop_cpu_write(addr, value);
                if !self.cart.owns_ppu_address(addr) {
                    self.ppu.write_register(addr, value, &mut *self.cart);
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
        if !self.need_halt && !self.apu.dmc_halt_pulse() {
            return;
        }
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
        if self.bios_hook == Some(self.pc) {
            self.run_bios_hook();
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

    /// The device on port 0 ($4016) or port 1 ($4017).
    pub fn device(&self, port: usize) -> InputDevice {
        self.peripherals[port & 1].device()
    }

    pub fn set_device(&mut self, port: usize, device: InputDevice) {
        let port = port & 1;
        if self.device(port) == device {
            return;
        }
        self.peripherals[port] = match device {
            InputDevice::Joypad => Peripheral::Joypad,
            InputDevice::Zapper => Peripheral::Zapper { aim: None, trigger: false },
            InputDevice::Vaus => Peripheral::Vaus { position: 128, fire: false, shift: 0xff },
        };
        self.last_ctrl_read[port] = self.cycle_count.wrapping_sub(2);
    }

    /// Aim in native 256x240 pixels, or off-screen with `None`.
    pub fn set_zapper(&mut self, port: usize, aim: Option<(u8, u8)>, trigger: bool) {
        if let Peripheral::Zapper { aim: xy, trigger: pulled } = &mut self.peripherals[port & 1] {
            *xy = aim;
            *pulled = trigger;
        }
    }

    /// Position increases to the right. The NES paddle sends its complement, MSB first.
    pub fn set_vaus(&mut self, port: usize, position: u8, fire: bool) {
        if let Peripheral::Vaus { position: knob, fire: pressed, .. } = &mut self.peripherals[port & 1] {
            *knob = position;
            *pressed = fire;
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn test_console() -> Nes {
        let mut rom = vec![0; 16 + 0x4000];
        rom[..5].copy_from_slice(b"NES\x1a\x01");
        Nes::from_rom(&rom).unwrap()
    }

    #[test]
    fn ntsc_phase_follows_the_executed_pre_render_dots() {
        let mut nes = test_console();
        nes.run_frame();
        let mut first = nes.ppu.ntsc_line_phases()[0];
        // Power-on enters an odd field. Leave rendering off for two frames,
        // then enable it across two more pre-render lines.
        for (mask, dots) in [(0, 89342), (0, 89342), (0x18, 89341), (0x18, 89342)] {
            nes.write(0x2001, mask);
            let before = *nes.ppu.ntsc_line_phases();
            nes.run_frame();
            assert_eq!(nes.ppu.ntsc_previous_line_phases(), &before);
            first = (first + (dots % 3 * 8) as u8) % 12;
            for (y, &phase) in nes.ppu.ntsc_line_phases().iter().enumerate() {
                assert_eq!(phase, (first + (y % 3 * 4) as u8) % 12);
            }
        }
    }

    #[test]
    fn zapper_never_samples_last_frames_pixel_in_the_output_pipeline() {
        let mut nes = test_console();
        nes.set_device(0, InputDevice::Zapper);
        nes.set_zapper(0, Some((0, 0)), false);
        nes.run_frame(); // start from vblank, after the power-on partial frame
        nes.ppu.palette[0] = 0x30;
        nes.run_frame();
        assert_eq!(nes.frame_buffer()[0], 0x30);
        nes.ppu.palette[0] = 0x0f;
        while (nes.ppu.scanline, nes.ppu.dot) != (0, 8) {
            nes.ppu.run_until(nes.ppu.master_clock + 4, &mut *nes.cart);
            assert_eq!(nes.bus_read(0x4016) & 8, 8);
        }
        assert_eq!(nes.frame_buffer()[0], 0x0f);
    }

    #[test]
    fn port_reads_restore_latched_vaus_and_live_zapper() {
        let mut nes = test_console();
        nes.set_device(0, InputDevice::Zapper);
        nes.set_zapper(0, None, true);
        nes.set_device(1, InputDevice::Vaus);
        nes.set_vaus(1, 0b0101_1001, false);
        nes.write(0x4016, 1);
        nes.read(0);
        nes.write(0x4016, 0);

        // Space port reads with another bus cycle so /OE clocks each bit.
        fn sample(nes: &mut Nes) -> u8 {
            nes.write(0, 0xe0);
            nes.read(0x4017)
        }
        assert_eq!(sample(&mut nes), 0xf0);
        nes.set_vaus(1, 0, true); // button is live, position waits for the next strobe
        assert_eq!(sample(&mut nes), 0xe8);
        let state = nes.save_state();
        nes.set_device(0, InputDevice::Joypad);
        nes.set_device(1, InputDevice::Joypad);
        nes.load_state(&state).unwrap();
        assert_eq!(nes.read(0x4016), 0xf8);
        for bit in [1, 0, 0, 1, 1, 0, 1] { // remaining six bits, then idle high
            assert_eq!(sample(&mut nes), 0xe8 | (bit << 4));
        }
    }
}
