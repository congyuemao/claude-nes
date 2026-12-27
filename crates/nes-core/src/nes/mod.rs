//! The console: CPU registers and devices, power, reset and running, and the
//! switches and sockets a front end uses. The rest is in the submodules:
//! - `timing`: the master clock, and what happens in every CPU cycle
//! - `bus`: the CPU's memory map
//! - `dma`: sprite and sample DMA
//! - `disk`: whether a disk game waits for another side
//! - `state`: save states

mod bus;
mod disk;
mod dma;
mod state;
#[cfg(test)]
mod tests;
mod timing;

use nes_cart::{BatteryFit, ConsoleType, Hooks, Mapper, RomInfo, Timing};

use crate::apu::{Apu, AudioResampler};
use crate::controller::{Controller, InputDevice, Peripheral};
use crate::ppu::Ppu;
use crate::vs::Cabinet;
use timing::half_cycle_clocks;

pub use crate::apu::Region;

/// The console a header asks for. A multi-region game runs as NTSC.
fn region_for(timing: Timing) -> Region {
    match timing {
        Timing::Pal => Region::Pal,
        Timing::Dendy => Region::Dendy,
        _ => Region::Ntsc,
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
            // The same game's in another kind of file, see `RomInfo`.
            twin_crc32: Option<u32>,
            damage: Option<String>,
            // What the battery RAM of a new cartridge holds.
            new_battery: Vec<u8>,
            // The Famicom's version of the Arkanoid paddle, see `set_famicom_paddle`.
            famicom_paddle: bool,
            // The cart's BIOS hook address (FDS disk header check).
            bios_hook: Option<u16>,
            // What the board asked for, and what of it is left to do in every
            // cycle once the PPU has taken its share.
            asked_hooks: Hooks,
            hooks: Hooks,
            // The master clock up to which the PPU may be left behind.
            ppu_due: i64,
            resampler: Option<AudioResampler>,
            // The arcade cabinet of a Vs. System game.
            pub(crate) vs: Option<Cabinet>,
            /// Bring everything to the present in every cycle, to have
            /// something to compare the shortcuts with.
            #[cfg(test)]
            in_step: bool,
            // The copy that finds out whether a disk game waits for a side.
            disk_trial: Option<Box<Nes>>,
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
    pub(crate) peripherals: [Peripheral; 2],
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

    /// The [`rom_crc32`](Self::rom_crc32) that the same disk has in a file with
    /// a header instead of one without, or the other way round.
    pub fn twin_crc32(&self) -> Option<u32> {
        self.twin_crc32
    }

    /// What is missing from the game's file, in words for the player.
    pub fn damage(&self) -> Option<&str> {
        self.damage.as_deref()
    }

    /// Build a console from a ROM image and power it on.
    pub fn from_rom(data: &[u8]) -> Result<Nes, String> {
        let (info, mapper) = nes_cart::load(data)?;
        let mut nes = Nes::new(&info, mapper);
        nes.connect_keyboard(crate::keyboard::wanted(data, info.crc32));
        Ok(nes)
    }

    /// Build a Famicom with the Disk System: `image` is an `.fds` file,
    /// `bios` the 8 KiB RAM adapter BIOS (disksys.rom).
    pub fn from_disk(image: &[u8], bios: &[u8]) -> Result<Nes, String> {
        let (info, mapper) = nes_cart::fds::load(image, bios)?;
        Ok(Nes::new(&info, mapper))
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
        self.disk_trial = None;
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
        self.disk_trial = None;
        self.cart.set_auto_disk(on)
    }

    fn run_bios_hook(&mut self) {
        // The FDS BIOS check takes a pointer to the expected header in $00/$01.
        let at = u16::from_le_bytes([self.ram[0], self.ram[1]]);
        let request = std::array::from_fn(|i| self.peek(at.wrapping_add(i as u16)));
        self.cart.bios_hook(&request);
    }

    pub fn new(info: &RomInfo, cart: Box<dyn Mapper>) -> Nes {
        let cabinet = match info.console_type {
            ConsoleType::VsSystem(system) => Some(system),
            _ => None,
        };
        let mut nes = Nes::assemble(region_for(info.timing), (info.mapper, info.submapper), info.crc32, cabinet, cart);
        nes.twin_crc32 = info.twin_crc32;
        nes.damage.clone_from(&info.damage);
        nes.new_battery = nes.battery_ram().map(<[u8]>::to_vec).unwrap_or_default();
        nes
    }

    fn assemble(
        region: Region,
        (mapper_id, submapper): (u16, u8),
        rom_crc32: u32,
        cabinet: Option<nes_cart::VsSystem>,
        cart: Box<dyn Mapper>,
    ) -> Nes {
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
            mapper_id,
            submapper,
            famicom_paddle: false,
            bios_hook: cart.bios_hook_address(),
            asked_hooks: cart.hooks(),
            hooks: cart.hooks(),
            ppu_due: i64::MIN,
            cart,
            rom_crc32,
            twin_crc32: None,
            damage: None,
            new_battery: Vec::new(),
            resampler: None,
            vs: None,
            #[cfg(test)]
            in_step: false,
            disk_trial: None,
        };
        nes.set_region(region);
        if let Some(system) = cabinet {
            nes.build_cabinet(system);
        }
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
        self.choose_ppu_sync();
    }

    fn power_on(&mut self) {
        self.a = 0;
        self.x = 0;
        self.y = 0;
        self.p = 0x24;
        self.sp = 0xFD;
        self.ram.fill(0);
        self.cycle_count = u64::MAX; // first increment makes it 0
        self.apu.reset(false);
        self.cart.reset(false);
        self.reset_sequence();
    }

    /// Replace the RAM contents, all zero at power-on, by the pattern a Famicom was seen to
    /// power on with most of the time: 00 FF four times, then FF 00 four times, and again.
    /// https://www.nesdev.org/wiki/Talk:CPU_power_up_state
    /// Zeros stay the rule: they start every other known game, while with this pattern
    /// Nobunaga's Ambition (U) crashes and F-1 Race hangs if Start is held.
    pub fn fill_ram_like_a_famicom(&mut self) {
        for (addr, byte) in self.ram.iter_mut().enumerate() {
            *byte = if (addr ^ addr >> 3) & 1 != 0 { 0xFF } else { 0 };
        }
    }

    /// Press the reset button.
    pub fn reset(&mut self) {
        self.settle();
        self.disk_trial = None;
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
        for _ in 0..8 {
            self.start_cycle(true);
            self.end_cycle(true);
        }
        self.settle();
    }

    // ================================================================== running

    pub fn cpu_state(&self) -> CpuState {
        CpuState { pc: self.pc, a: self.a, x: self.x, y: self.y, p: self.p, sp: self.sp, cycles: self.cycle_count }
    }

    /// Execute one instruction (plus an interrupt sequence if one is pending afterwards).
    pub fn step(&mut self) {
        let frame = self.ppu.frame_count;
        self.run_instruction();
        self.settle();
        self.disk_question_after(frame);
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
        self.disk_question_after(f);
    }

    /// Run a number of CPU cycles (at instruction granularity).
    pub fn run_cycles(&mut self, cycles: u64) {
        let start = self.cycle_count;
        let mut frame = self.ppu.frame_count;
        while self.cycle_count.wrapping_sub(start) < cycles {
            self.run_instruction();
            if self.ppu.frame_count != frame {
                self.settle();
                self.disk_question_after(frame);
                frame = self.ppu.frame_count;
            }
        }
        self.settle();
        self.disk_question_after(frame);
    }

    /// 256x240 frame of 9-bit color indices (6-bit palette index | emphasis << 6).
    /// Above them, bits 9-11 name the RGB PPU of an arcade cabinet, whose
    /// colours are others (0: a home console's 2C02). `palette::frame_to_rgba`
    /// and `ntsc::NtscFilter` know what to do with them.
    pub fn frame_buffer(&self) -> &[u16] {
        self.ppu.frame_buffer()
    }

    /// Whether the game has read this controller port after CPU cycle `cycle`.
    /// It need not do so in every frame. The ports of an arcade cabinet are
    /// wired in ways of their own, so there either will do.
    pub fn port_read_after(&self, port: usize, cycle: u64) -> bool {
        let read = |port: usize| (cycle.wrapping_add(1)..=self.cycle_count).contains(&self.last_ctrl_read[port & 1]);
        read(port) || self.vs.is_some() && read(port ^ 1)
    }

    /// The buttons held on a controller. On a Vs. cabinet, Select is a coin
    /// and Start begins the game (see `vs::VsControls`).
    pub fn set_buttons(&mut self, port: usize, buttons: u8) {
        if self.vs.is_some() {
            return self.set_vs_buttons(port & 1, buttons);
        }
        self.controllers[port & 1].buttons = buttons;
    }

    /// The device on port 0 ($4016) or port 1 ($4017).
    pub fn device(&self, port: usize) -> InputDevice {
        self.peripherals[port & 1].device()
    }

    pub fn set_device(&mut self, port: usize, device: InputDevice) {
        let port = port & 1;
        // The controls of a cabinet are fixed to it.
        if self.device(port) == device || self.vs.is_some() {
            return;
        }
        self.peripherals[port] = Peripheral::new(device);
        self.disk_trial = None; // It has the old one.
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

    /// Whether `InputDevice::Vaus` on port 1 is the paddle sold with the Famicom games. It
    /// connects to other data lines than the NES version, so each reads as nothing in a
    /// game made for the other. `load_game` sets this for the games it knows; it belongs to
    /// the cartridge and is not part of save states.
    pub fn set_famicom_paddle(&mut self, famicom: bool) {
        self.famicom_paddle = famicom;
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

    /// Load a battery file. What a short one does not say is as in a new
    /// cartridge, not as the game had it until now. The game has to start
    /// again after this ([`reset`](Self::reset)): it does not know about the
    /// change, and a disk drive has stopped.
    pub fn load_battery_ram(&mut self, data: &[u8]) -> BatteryFit {
        let fit = self.cart.load_battery_ram(data);
        if fit == BatteryFit::Partial && data.len() < self.new_battery.len() {
            let _ = self.cart.load_battery_ram(&self.new_battery);
            let _ = self.cart.load_battery_ram(data);
        }
        fit
    }

    /// Whether this battery file is certainly another game's.
    pub fn is_battery_of_another_game(&self, data: &[u8]) -> bool {
        self.cart.is_battery_of_another_game(data)
    }
}
