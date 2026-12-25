//! Cycle-accurate NES emulation core: 2A03 CPU, 2C02 PPU, bus timing and DMA.
//! Cartridges come from `nes-cart`, audio from `nes-apu`.
//!
//! Front ends start at [`load_game`] (or [`load_game_at`] for a file on
//! disk), then drive the returned [`Nes`] one frame at a time.

pub mod controller;
pub mod cpu;
pub mod keyboard;
pub mod load;
pub mod nes;
pub mod ntsc;
pub mod palette;
pub mod ppu;
pub mod rgb;
pub mod vs;

/// The APU lives in its own crate; re-exported here for convenience.
pub mod apu {
    pub use nes_apu::*;
}

pub use controller::*;
pub use load::{find_fds_bios, load_game, load_game_at, name_suggests_pal, refusal, LoadError};
pub use nes::{CpuState, Nes, Region};
pub use nes_cart::{fds::{can_be_bios, is_disk_image}, BatteryFit, Refusal, VsPpu, VsProtection, VsSystem};
pub use ppu::{HEIGHT, WIDTH};
pub use vs::VsControls;

/// "Disk 1 Side A" for side 0, "Disk 1 Side B" for side 1, and so on.
pub fn disk_side_name(side: usize) -> String {
    format!("Disk {} Side {}", side / 2 + 1, if side.is_multiple_of(2) { 'A' } else { 'B' })
}
