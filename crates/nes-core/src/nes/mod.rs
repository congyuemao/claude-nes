//! The console: CPU registers, memory map, master-clock timing, DMA and interrupt lines.
//!
//! Timing model (same idea as Mesen): a master clock counter. Every CPU bus access is one
//! CPU cycle split in two halves. The PPU belongs at the master clock at both halves,
//! the APU and the cartridge are clocked once per CPU cycle at the start, and the interrupt
//! lines are sampled at the end of each cycle (so the 6502 "poll on the second-to-last
//! cycle" behavior falls out naturally).
//!
//! The PPU does not have to run at every half cycle to give the right answer. Unless the
//! board ties the two sides together (`Hooks::ppu_in_step`), it is left behind until
//! something could tell the difference: a register access, a write to the board, or the
//! start or end of vertical blanking. It then catches up, whole tiles at a time.

mod dma;
mod state;

use nes_cart::{BatteryFit, Hooks, Mapper, RomInfo, Timing};

use crate::apu::{Apu, AudioResampler};
use crate::controller::{Controller, InputDevice, Peripheral};
use crate::ppu::Ppu;

pub use crate::apu::Region;

/// The console a header asks for. A multi-region game runs as NTSC.
fn region_for(timing: Timing) -> Region {
    match timing {
        Timing::Pal => Region::Pal,
        Timing::Dendy => Region::Dendy,
        _ => Region::Ntsc,
    }
}

/// Master clocks in the first and second half of a CPU cycle, and how far the
/// PPU's clock edge trails the CPU's.
fn half_cycle_clocks(region: Region) -> (i64, i64, i64) {
    match region {
        Region::Ntsc => (6, 6, 1),
        Region::Pal => (8, 8, 1),
        Region::Dendy => (7, 8, 1),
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
            hooks: Hooks,
            // The master clock up to which the PPU may be left behind.
            ppu_due: i64,
            // The header named the TV system (NES 2.0, or the iNES PAL bit).
            header_region: bool,
            resampler: Option<AudioResampler>,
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
    pub(crate) x: u8,
    pub(crate) y: u8,
    pub(crate) sp: u8,
    pub pc: u16,
    pub(crate) p: u8,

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
    pub(crate) master_clock: i64,
    /// CPU cycles since power-on.
    pub cycle_count: u64,
    start_clocks: i64,
    end_clocks: i64,
    ppu_offset: i64,

    // ---- devices
    pub(crate) ram: Vec<u8>,
    pub(crate) open_bus: u8,
    internal_bus: u8,
    pub ppu: Ppu,
    pub apu: Apu,
    pub(crate) controllers: [Controller; 2],
    peripherals: [Peripheral; 2],
    pending_strobe: Option<u8>,
    last_ctrl_read: [u64; 2],
    last_ctrl_value: [u8; 2],
    pub region: Region,
    pub mapper_id: u16,
    pub(crate) submapper: u8,
}

impl Nes {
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

    /// Turn to the next FDS side (after the last, back to the first) and
    /// return it, or `None` for a cartridge.
    pub fn flip_disk(&mut self) -> Option<usize> {
        let sides = self.disk_sides();
        let next = self.disk_inserted().map_or(0, |side| (side + 1) % sides.max(1));
        (sides > 0).then(|| {
            self.insert_disk(Some(next));
            next
        })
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
        let region = region_for(info.timing);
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
            apu: Apu::new(region),
            controllers: [Controller::default(), Controller::default()],
            peripherals: Default::default(),
            pending_strobe: None,
            last_ctrl_read: [u64::MAX - 1; 2],
            last_ctrl_value: [0; 2],
            region,
            mapper_id: info.mapper,
            submapper: info.submapper,
            bios_hook: cart.bios_hook_address(),
            hooks: cart.hooks(),
            ppu_due: i64::MIN,
            header_region: info.nes2 || info.timing != nes_cart::Timing::Ntsc,
            cart,
            rom_crc32: info.crc32,
            resampler: None,
        };
        nes.ppu.cart_watches_bus = nes.hooks.ppu_bus_address;
        nes.set_region(region);
        nes.power_on();
        nes
    }

    pub fn set_region(&mut self, region: Region) {
        self.catch_up_ppu();
        self.region = region;
        (self.start_clocks, self.end_clocks, self.ppu_offset) = half_cycle_clocks(region);
        self.ppu.set_region(region);
        self.ppu_due = i64::MIN;
        self.apu.set_region(region);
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
        self.settle();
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
        self.settle();
    }

    // ================================================================== cycle timing

    /// Let the PPU reach the present if it could have changed something the
    /// console sees by itself.
    #[inline]
    fn clock_ppu(&mut self) {
        let now = self.master_clock - self.ppu_offset;
        if now >= self.ppu_due {
            self.ppu.run_until(now, &mut *self.cart);
            if !self.hooks.ppu_in_step {
                self.ppu_due = self.ppu.next_event();
            }
        }
    }

    /// Bring the PPU to the present: before anything looks at it, changes it
    /// or changes what it reads from the cartridge.
    fn catch_up_ppu(&mut self) {
        self.ppu.run_until(self.master_clock - self.ppu_offset, &mut *self.cart);
        self.ppu.draw_waiting_pixels();
        if !self.hooks.ppu_in_step {
            self.ppu_due = self.ppu.next_event();
        }
    }

    #[inline]
    pub(crate) fn start_cycle(&mut self, for_read: bool) {
        self.master_clock += if for_read { self.start_clocks - 1 } else { self.start_clocks + 1 };
        self.cycle_count = self.cycle_count.wrapping_add(1);
        self.clock_ppu();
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
        if self.hooks.cpu_clock {
            self.cart.cpu_clock();
        }
        if let Some(r) = &mut self.resampler {
            let expansion = if self.hooks.audio { self.cart.audio_output() } else { 0.0 };
            r.push(self.apu.output() + expansion);
        }
    }

    #[inline]
    pub(crate) fn end_cycle(&mut self, for_read: bool) {
        self.master_clock += if for_read { self.end_clocks + 1 } else { self.end_clocks - 1 };
        self.clock_ppu();

        // NMI: edge detector sampled during phi2 of each cycle.
        self.prev_need_nmi = self.need_nmi;
        let nmi_line = self.ppu.nmi_output();
        if !self.prev_nmi_line && nmi_line {
            self.need_nmi = true;
        }
        self.prev_nmi_line = nmi_line;

        // IRQ: level sampled; what matters is the state at the end of the second-to-last cycle.
        self.prev_run_irq = self.run_irq;
        self.run_irq = (self.apu.irq() || (self.hooks.irq && self.cart.irq())) && (self.p & crate::cpu::FLAG_I) == 0;
    }

    // ================================================================== CPU-visible access

    /// One CPU read cycle (with DMA hijacking and full device clocking).
    #[inline]
    pub(crate) fn read(&mut self, addr: u16) -> u8 {
        if self.need_halt || self.apu.dmc_halt_pulse() {
            self.run_dma(addr);
        }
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
        self.catch_up_ppu(); // the Zapper looks at the screen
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
            0x2000..=0x3FFF => {
                self.catch_up_ppu();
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
                self.cart.cpu_write(addr, value)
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

    // ================================================================== running

    pub fn cpu_state(&self) -> CpuState {
        CpuState { pc: self.pc, a: self.a, x: self.x, y: self.y, p: self.p, sp: self.sp, cycles: self.cycle_count }
    }

    /// Execute one instruction (plus an interrupt sequence if one is pending afterwards).
    pub fn step(&mut self) {
        self.run_instruction();
        self.settle();
    }

    /// Bring every device to the present. The public functions that run the
    /// console end with this, so whoever looks at it sees a consistent whole.
    fn settle(&mut self) {
        self.catch_up_ppu();
        self.apu.settle();
        if let Some(r) = &mut self.resampler {
            r.settle();
        }
    }

    /// `step`, leaving the PPU behind if it may be.
    fn run_instruction(&mut self) {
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
        let start = self.cycle_count;
        while self.ppu.frame_count == f && self.cycle_count.wrapping_sub(start) < 200_000 {
            self.run_instruction();
        }
        self.settle();
    }

    /// Run a number of CPU cycles (at instruction granularity).
    pub fn run_cycles(&mut self, cycles: u64) {
        let start = self.cycle_count;
        while self.cycle_count.wrapping_sub(start) < cycles {
            self.run_instruction();
        }
        self.settle();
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
        self.peripherals[port] = Peripheral::new(device);
        self.last_ctrl_read[port] = self.cycle_count.wrapping_sub(2);
    }

    /// Aim in native 256x240 pixels, or off-screen with `None`.
    pub fn set_zapper(&mut self, port: usize, aim: Option<(u8, u8)>, trigger: bool) {
        self.peripherals[port & 1].aim_zapper(aim, trigger);
    }

    /// Position increases to the right. The NES paddle sends its complement, MSB first.
    pub fn set_vaus(&mut self, port: usize, position: u8, fire: bool) {
        self.peripherals[port & 1].turn_vaus(position, fire);
    }

    // ================================================================== audio

    pub fn enable_audio(&mut self, sample_rate: u32) {
        self.resampler = Some(AudioResampler::new(self.region.cpu_hz(), sample_rate));
    }

    /// Move generated audio samples (mono f32) into `out`.
    pub fn take_audio(&mut self, out: &mut Vec<f32>) {
        if let Some(r) = &mut self.resampler {
            r.drain(out);
        }
    }

    // ================================================================== battery

    pub fn battery_ram(&self) -> Option<&[u8]> {
        self.cart.battery_ram()
    }
    pub fn load_battery_ram(&mut self, data: &[u8]) -> BatteryFit {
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
