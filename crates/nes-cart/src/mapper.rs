//! The `Mapper` trait: the interface between the console and a cartridge board.
//!
//! Timing contract (the console guarantees this ordering):
//!
//! * `cpu_clock()` is called exactly once per CPU cycle (once per M2 cycle), at the start of
//!   the cycle, before that cycle's memory access.
//! * `cpu_read` / `cpu_write` are called for CPU accesses to `$4020-$FFFF`.
//! * `snoop_cpu_write` is called for every CPU write to `$2000-$401F` (PPU/APU/IO registers),
//!   for boards that watch those (MMC5).
//! * `ppu_bus_address(addr)` is called every time the PPU drives a new address on its bus:
//!   before every pattern/nametable/attribute fetch during rendering (including garbage
//!   fetches and sprite fetches at dots 257-320), and when `$2006`/`$2007` accesses change the
//!   VRAM address. This is what MMC3-style A12 IRQ counters watch.
//! * `ppu_read` / `ppu_write` are the actual data accesses to `$0000-$3EFF`.
//! * `irq()` is sampled by the CPU every cycle.

use crate::base::CartBase;

pub trait Mapper: Send {
    fn base(&self) -> &CartBase;
    fn base_mut(&mut self) -> &mut CartBase;

    /// Short board name, e.g. "MMC3".
    fn name(&self) -> &'static str;

    /// CPU read from `$4020-$FFFF`. `open_bus` is the current CPU data bus value; return it
    /// for addresses the board does not drive.
    fn cpu_read(&mut self, addr: u16, open_bus: u8) -> u8 {
        self.base().cpu_read(addr, open_bus)
    }

    /// Side-effect-free read (debuggers, tracing).
    fn cpu_peek(&self, addr: u16) -> u8 {
        self.base().cpu_read(addr, 0)
    }

    /// CPU write to `$4020-$FFFF`.
    fn cpu_write(&mut self, addr: u16, value: u8) {
        if (0x6000..0x8000).contains(&addr) {
            self.base_mut().write_prg_ram(addr, value);
        }
    }

    /// CPU write to `$2000-$401F` (observe only).
    fn snoop_cpu_write(&mut self, _addr: u16, _value: u8) {}

    /// Drive the Datach optical scanner's digital output. A host can supply
    /// the timed light/dark waveform of a swipe between CPU cycles.
    fn set_barcode_sensor(&mut self, _high: bool) {}

    /// PPU read from `$0000-$3EFF`.
    fn ppu_read(&mut self, addr: u16) -> u8 {
        self.base().ppu_read(addr)
    }

    fn ppu_peek(&self, addr: u16) -> u8 {
        self.base().ppu_read(addr)
    }

    /// PPU write to `$0000-$3EFF`.
    fn ppu_write(&mut self, addr: u16, value: u8) {
        self.base_mut().ppu_write(addr, value)
    }

    /// The PPU placed `addr` on its address bus (see module docs).
    fn ppu_bus_address(&mut self, _addr: u16) {}

    /// Called once per CPU cycle.
    fn cpu_clock(&mut self) {}

    /// IRQ line from the cartridge.
    fn irq(&self) -> bool {
        false
    }

    /// Expansion audio output, on the same scale as the APU's `output()` (≈0.0..=1.0 for
    /// full-scale 2A03 output). Called once per CPU cycle after `cpu_clock`.
    fn audio_output(&self) -> f32 {
        0.0
    }

    /// Reset button (`soft = true`) or power cycle.
    fn reset(&mut self, _soft: bool) {}

    /// Battery-backed RAM contents to persist, if any.
    fn battery_ram(&self) -> Option<&[u8]> {
        let b = self.base();
        if !b.battery {
            return None;
        }
        // Boards may resize prg_ram after construction; fall back to all of it.
        if b.battery_len > 0 {
            if let Some(s) = b.prg_ram.get(b.battery_offset..b.battery_offset + b.battery_len) {
                return Some(s);
            }
        }
        if b.prg_ram.is_empty() {
            None
        } else {
            Some(&b.prg_ram)
        }
    }

    /// Accepts either just the battery-backed bank or a legacy save of all PRG RAM.
    fn load_battery_ram(&mut self, data: &[u8]) {
        let b = self.base_mut();
        let fits = b.battery_offset + b.battery_len <= b.prg_ram.len();
        if b.battery_len > 0 && fits && data.len() != b.prg_ram.len() {
            let n = data.len().min(b.battery_len);
            let off = b.battery_offset;
            b.prg_ram[off..off + n].copy_from_slice(&data[..n]);
        } else {
            let n = data.len().min(b.prg_ram.len());
            b.prg_ram[..n].copy_from_slice(&data[..n]);
        }
    }
}
