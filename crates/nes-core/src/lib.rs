//! Cycle-accurate NES emulation core: 2A03 CPU, 2C02 PPU, bus timing and DMA.
//! Cartridges come from `nes-cart`, audio from `nes-apu`.

pub mod controller;
pub mod cpu;
pub mod nes;
pub mod ntsc;
pub mod palette;
pub mod ppu;

/// The APU lives in its own crate; re-exported here for convenience.
pub mod apu {
    pub use nes_apu::*;
}

pub use controller::*;
pub use nes::{CpuState, Nes, Region};
pub use nes_cart::fds::is_disk_image;

/// "Disk 1 Side A" for side 0, "Disk 1 Side B" for side 1, and so on.
pub fn disk_side_name(side: usize) -> String {
    format!("Disk {} Side {}", side / 2 + 1, if side % 2 == 0 { 'A' } else { 'B' })
}
pub use ppu::{HEIGHT, WIDTH};
