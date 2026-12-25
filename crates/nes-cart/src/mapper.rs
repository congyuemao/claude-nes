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
//!
//! That is what a board gets by default (`Hooks::ALL`). Few boards need all of it, so `hooks()`
//! names what may be left out, delivered in bulk or done late (`PpuSync`).

use crate::base::CartBase;

/// Which of the hooks that run every CPU cycle or PPU dot a board implements.
/// The console skips the calls the board would answer with the empty defaults
/// below: most cartridges have no IRQ counter and no sound chip, yet these
/// calls run millions of times a second. The answer may depend on the board's
/// registers: the console asks when the cartridge goes in, after every write
/// to `$8000-$FFFF` and after loading a state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hooks {
    pub cpu_clock: bool,
    pub ppu_bus_address: bool,
    pub irq: bool,
    pub audio: bool,
    pub ppu: PpuSync,
}

/// How closely the PPU has to follow the CPU for a board. The console always
/// catches up before a `cpu_write` or an access to a PPU register; the
/// question is what may happen in between.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PpuSync {
    /// Nothing: the board's CPU side and PPU side do not affect each other.
    Loose,
    /// Only an MMC3-style IRQ counter, clocked by rises of PPU A12 after a
    /// number of `cpu_clock`s with A12 low. The console may deliver both late
    /// as long as they stay in order: `cpu_clocks` in bulk, and
    /// `ppu_bus_address` just when A12 changes. `clocks_to_irq` tells it when
    /// it has to look up.
    A12Counter,
    /// Anything: both sides run in step, cycle by cycle.
    Strict,
}

impl Hooks {
    pub const ALL: Hooks =
        Hooks { cpu_clock: true, ppu_bus_address: true, irq: true, audio: true, ppu: PpuSync::Strict };
    pub const NONE: Hooks =
        Hooks { cpu_clock: false, ppu_bus_address: false, irq: false, audio: false, ppu: PpuSync::Loose };
}

/// How well a battery save file matched the cartridge's battery-backed memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use]
pub enum BatteryFit {
    /// A size this board saves: all of it was used.
    Exact,
    /// Another size (an older version, or another emulator's idea of the
    /// board). The common part was used; keep the file before replacing it.
    Partial,
    /// Nothing was used.
    Refused,
}

pub trait Mapper: Send {
    fn base(&self) -> &CartBase;
    fn base_mut(&mut self) -> &mut CartBase;

    /// The hooks this board needs. `Hooks::ALL` is always correct; leaving out
    /// one the board overrides is a bug (`mappers/tests/hooks.rs` checks).
    fn hooks(&self) -> Hooks {
        Hooks::ALL
    }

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

    /// True for a `$2000-$3FFF` address that this board's console decodes as
    /// its own register instead of a PPU mirror (V.R. Technology OneBus
    /// `$2010-$201F`). The board receives the write via `snoop_cpu_write`.
    fn owns_ppu_address(&self, _addr: u16) -> bool {
        false
    }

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

    /// `count` CPU cycles without a change of PPU A12 (`PpuSync::A12Counter`).
    fn cpu_clocks(&mut self, count: u32) {
        for _ in 0..count {
            self.cpu_clock();
        }
    }

    /// For `PpuSync::A12Counter`: how many more times A12 has to clock the
    /// counter before the IRQ line can rise. `None`: not before the next write.
    fn clocks_to_irq(&self) -> Option<u32> {
        Some(1)
    }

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
    fn load_battery_ram(&mut self, data: &[u8]) -> BatteryFit {
        copy_battery_range(self.base_mut(), data)
    }
    /// Whether this battery file is certainly another game's. Only a whole disk
    /// says which game it is.
    fn is_battery_of_another_game(&self, _data: &[u8]) -> bool {
        false
    }

    /// Famicom Disk System sides in the drive's disk (0 for cartridges).
    fn disk_sides(&self) -> usize {
        0
    }

    /// The side in the drive, or the one being inserted.
    fn disk_inserted(&self) -> Option<usize> {
        None
    }

    /// Eject the disk; insert `side` after the time a real swap takes.
    fn insert_disk(&mut self, _side: Option<usize>) {}

    /// Let the drive swap sides when a game asks for another one.
    fn set_auto_disk(&mut self, _on: bool) {}

    /// For how many frames the board has been asking whether the game is
    /// waiting for another disk side. The console answers by changing the disk
    /// in a copy of itself (`nes-core`, `nes/disk.rs`).
    fn disk_question(&self) -> Option<u32> {
        None
    }

    /// The copy starts only now: count the frames from here.
    fn restart_disk_question(&mut self) {}

    /// A copy of the board, for that.
    fn copy_board(&self) -> Option<Box<dyn Mapper>> {
        None
    }

    /// In the copy: change the disk and watch what the game does.
    fn start_disk_trial(&mut self) {}

    /// The side the game waits for, once that is known.
    fn disk_wanted(&self) -> Option<usize> {
        None
    }

    /// The answer the copy has found.
    fn set_disk_wanted(&mut self, _side: usize) {}

    /// A BIOS routine the console reports through `bios_hook` just before
    /// executing it (the FDS disk header check).
    fn bios_hook_address(&self) -> Option<u16> {
        None
    }

    /// The FDS BIOS is about to compare the inserted side's header with the
    /// 10 bytes of `request` (`$FF` = any).
    fn bios_hook(&mut self, _request: &[u8; 10]) {}

    /// Serialize all board registers and writable memory.
    fn save_state(&self) -> Vec<u8>;
    /// Restore atomically, retaining the cartridge's ROM and board wiring.
    fn load_state(&mut self, data: &[u8]) -> Result<(), String>;
}

/// `Mapper::load_battery_ram` for boards without special cases.
pub(crate) fn copy_battery_range(b: &mut CartBase, data: &[u8]) -> BatteryFit {
    if !b.battery || b.prg_ram.is_empty() || data.is_empty() {
        return BatteryFit::Refused;
    }
    let fits = b.battery_offset + b.battery_len <= b.prg_ram.len();
    let ram = if b.battery_len > 0 && fits && data.len() != b.prg_ram.len() {
        &mut b.prg_ram[b.battery_offset..b.battery_offset + b.battery_len]
    } else {
        &mut b.prg_ram[..]
    };
    copy_battery(ram, data)
}

/// Copy the common part of a battery file into `ram`.
pub(crate) fn copy_battery(ram: &mut [u8], data: &[u8]) -> BatteryFit {
    let n = data.len().min(ram.len());
    ram[..n].copy_from_slice(&data[..n]);
    if data.len() == ram.len() {
        BatteryFit::Exact
    } else {
        BatteryFit::Partial
    }
}

pub(crate) fn encode<T: serde::Serialize>(board: &T, base: &CartBase) -> Vec<u8> {
    let chr_ram = if base.chr_is_ram {
        base.chr.as_slice()
    } else {
        &[]
    };
    bincode::serialize(&(board, chr_ram)).expect("serialize mapper")
}

pub(crate) fn decode<T: serde::de::DeserializeOwned>(data: &[u8]) -> Result<(T, Vec<u8>), String> {
    use bincode::Options;
    bincode::DefaultOptions::new()
        .with_fixint_encoding()
        .with_limit(data.len() as u64)
        .deserialize(data)
        .map_err(|e| format!("Invalid mapper state: {e}"))
}

macro_rules! impl_mapper_state {
    ($($restore:ident)?) => {
        fn save_state(&self) -> Vec<u8> {
            crate::mapper::encode(self, self.base())
        }

        fn load_state(&mut self, data: &[u8]) -> Result<(), String> {
            let (mut saved, chr_ram): (Self, _) = crate::mapper::decode(data)?;
            saved.base_mut().extend_nametables(self.base());
            saved.base().check_memory(self.base(), &chr_ram)?;
            $(saved.$restore(self)?;)?
            saved.base_mut().attach_memory(self.base_mut(), chr_ram);
            *self = saved;
            Ok(())
        }
    };
}
pub(crate) use impl_mapper_state;

#[cfg(test)]
#[track_caller]
pub(crate) fn rejects<T>(live: &mut T, corrupt: impl FnOnce(&mut T))
where
    T: Mapper + serde::Serialize + serde::de::DeserializeOwned,
{
    let before = live.save_state();
    let (mut saved, _): (T, _) = decode(&before).unwrap();
    corrupt(&mut saved);
    assert!(live.load_state(&encode(&saved, live.base())).is_err());
    assert!(live.save_state() == before, "failed load changed the live board");
}
