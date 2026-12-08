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
pub use ppu::{HEIGHT, WIDTH};
