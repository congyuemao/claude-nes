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

/// True when a ROM file name carries a European-only region tag:
/// "(E)", "(Europe)", "(EU)" or "(PAL)", alone or with other European
/// countries ("(Europe, Australia)"). "(UE)", "(USA, Europe)" and "(W)" are
/// not: those cartridges ran on NTSC consoles too.
pub fn name_suggests_pal(file_name: &str) -> bool {
    file_name.split('(').skip(1).filter_map(|s| s.split(')').next()).any(|group| {
        let parts: Vec<String> = group.split(',').map(|p| p.trim().to_ascii_lowercase()).collect();
        let european = |p: &str| matches!(p, "e" | "europe" | "eu" | "pal" | "australia" | "germany" | "france" | "spain" | "italy" | "uk" | "sweden" | "netherlands");
        parts.iter().any(|p| matches!(p.as_str(), "e" | "europe" | "eu" | "pal"))
            && parts.iter().all(|p| european(p))
    })
}

#[cfg(test)]
mod name_tests {
    #[test]
    fn european_only_tags_suggest_pal() {
        for name in ["Tennis (E) [!].nes", "Mario Bros. (E) (PRG0) [!].nes", "Elite (Europe).nes", "X (PAL).nes", "Y (Europe, Australia).nes"] {
            assert!(super::name_suggests_pal(name), "{name}");
        }
        for name in ["Holy Diver (UE) (CE).nes", "Star Wars (W) (AM).nes", "Z (USA, Europe).nes", "Contra (J) [!].nes", "Eagle (Elite).nes", "Plain.nes"] {
            assert!(!super::name_suggests_pal(name), "{name}");
        }
    }
}

/// "Disk 1 Side A" for side 0, "Disk 1 Side B" for side 1, and so on.
pub fn disk_side_name(side: usize) -> String {
    format!("Disk {} Side {}", side / 2 + 1, if side % 2 == 0 { 'A' } else { 'B' })
}
pub use ppu::{HEIGHT, WIDTH};
