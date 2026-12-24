//! Board implementations and the mapper factory.
//!
//! To add a board: create `src/mappers/<name>.rs` implementing `Mapper`, declare the module
//! below, and add its iNES number(s) to `create` and `SUPPORTED`. Its `hooks` can stay at the
//! default until it works; then name only what it uses, and `tests/hooks.rs` checks the claim.

use crate::mapper::Mapper;
use crate::rom::{Mirroring, RomInfo};

mod a12;
mod aa6023;
mod action53;
mod axrom;
mod bandai;
mod bnrom;
mod camerica;
mod cne;
mod cnrom;
mod color_dreams;
mod cprom;
mod discrete;
mod fme7;
mod gxrom;
mod irem;
mod j87;
mod jaleco;
mod karaoke;
mod latches;
mod maxi15;
mod mmc1;
mod mmc2;
mod mmc3;
mod mmc5;
mod mmc5_audio;
mod multicarts;
mod namco163;
mod names;
mod nina;
mod onebus;
pub mod nrom;
mod pattern_latches;
mod racermate;
mod rambo;
mod sachen;
mod speech;
mod sunsoft;
mod taito;
mod tc112;
mod unrom512;
mod uxrom;
mod vrc;
mod vrc13;
mod vrc6;
mod vrc7;
mod vs_system;

#[cfg(test)]
mod tests;

pub use mmc1::NWC_DIP_SWITCHES;
pub(crate) use names::board_name;

fn single_screen(upper: bool) -> Mirroring {
    if upper {
        Mirroring::SingleScreenB
    } else {
        Mirroring::SingleScreenA
    }
}

fn hv_mirroring(value: u8) -> Mirroring {
    if value & 1 == 0 {
        Mirroring::Vertical
    } else {
        Mirroring::Horizontal
    }
}

fn mmc_mirroring(value: u8) -> Mirroring {
    match value & 3 {
        0 => Mirroring::SingleScreenA,
        1 => Mirroring::SingleScreenB,
        _ => hv_mirroring(value),
    }
}

/// Mapper numbers this build supports (used for coverage reports).
pub const SUPPORTED: &[u16] = &[
    0, 1, 2, 3, 4, 5, 7, 9, 10, 11, 13, 15, 16, 18, 19, 21, 22, 23, 24, 25, 26, 28, 30, 32, 33, 34,
    37, 38, 41, 47, 48, 57, 58, 61, 62, 64, 65, 66, 67, 68, 69, 70, 71, 72, 73, 75, 76, 77, 78, 79,
    80, 82, 85, 86, 87, 88, 89, 92, 93, 94, 95, 96, 97, 99, 101, 105, 107, 113, 118, 119, 133, 140,
    141, 144, 145, 146, 147, 148, 149, 150, 152, 153, 154, 155, 156, 157, 158, 159, 168, 177, 179, 180,
    184, 185, 188, 189, 193, 200, 201, 202, 203, 206, 207, 210, 212, 213, 224, 225, 226, 227, 228, 229,
    231, 232, 233, 234, 235, 240, 241, 242, 243, 246, 256, 268,
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CartError {
    UnsupportedMapper { mapper: u16, submapper: u8 },
}

impl std::fmt::Display for CartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CartError::UnsupportedMapper { mapper, submapper } => {
                write!(f, "unsupported mapper {mapper} (submapper {submapper})")
            }
        }
    }
}

impl std::error::Error for CartError {}

/// Build a board from parsed metadata. For mapper 30 the generic parser
/// collapses flags 0x08 and 0x09 into FourScreen. Assume the original
/// switchable one-screen board here. Use crate::load to resolve both wirings.
pub fn create(info: &RomInfo) -> Result<Box<dyn Mapper>, CartError> {
    create_with_header(info, 0)
}

pub(crate) fn create_with_header(info: &RomInfo, flags6: u8) -> Result<Box<dyn Mapper>, CartError> {
    let unsupported = CartError::UnsupportedMapper { mapper: info.mapper, submapper: info.submapper };
    let m: Box<dyn Mapper> = match info.mapper {
        0 => Box::new(nrom::Nrom::new(info)),
        1 | 105 | 155 => Box::new(mmc1::Mmc1::new(info)),
        2 | 94 | 180 => Box::new(uxrom::new(info)),
        // A CNROM latch only exists to switch CHR banks; with a single 8 KiB CHR ROM
        // there is nothing to switch. The licensed boards built that way are the
        // copy-protected ones whose latch drives the CHR ROM's chip selects (Othello,
        // Spy vs Spy, ...). Mapper 185 was split from 3 after iNES, so old headers
        // still say 3. Known images (both Othello revisions among them) take their
        // key from the Mesen2 list in cnrom.rs; for any other image the protected
        // board only blanks the first two pattern reads after reset, so an
        // unprotected game is unaffected.
        3 if !info.nes2 && info.chr_rom.len() == 0x2000 => Box::new(cnrom::Protected::new(info)),
        3 | 87 if crate::db::is_j87(info) => Box::new(j87::new(info)),
        3 => Box::new(cnrom::new(info)),
        4 if matches!(info.submapper, 0 | 1 | 2 | 4) => Box::new(mmc3::Mmc3::new(info)),
        5 => Box::new(mmc5::Mmc5::new(info)),
        7 => Box::new(axrom::new(info)),
        9 | 10 => Box::new(mmc2::LatchBoard::new(info)),
        11 | 144 => Box::new(color_dreams::new(info)),
        13 => Box::new(cprom::new(info)),
        15 | 41 | 57 | 58 | 61 | 62 | 200 | 201 | 202 | 203 | 212 | 213 | 225 | 226 | 227 | 228
        | 229 | 231 | 232 | 233 | 235 | 241 | 242 => Box::new(multicarts::Multicart::new(info)),
        16 | 153 | 157 | 159 => Box::new(bandai::Bandai::new(info)),
        18 => Box::new(jaleco::Ss88006::new(info)),
        19 | 210 => Box::new(namco163::Namco::new(info)),
        21 | 22 | 23 | 25 => Box::new(vrc::Vrc24::new(info)),
        24 | 26 => Box::new(vrc6::Vrc6::new(info)),
        28 => Box::new(action53::Action53::new(info)),
        30 => Box::new(unrom512::Unrom512::new(info, flags6 & 9 == 9)),
        32 | 65 => Box::new(irem::Irem::new(info)),
        33 | 48 => Box::new(taito::Tc0190::new(info)),
        34 => Box::new(bnrom::new(info)),
        38 | 70 | 78 | 89 | 97 | 101 | 107 | 113 | 133 | 145 | 148 | 149 | 152 | 177 | 179
        | 184 | 240 => Box::new(latches::new(info)),
        64 | 158 => Box::new(rambo::Rambo::new(info)),
        66 | 140 => Box::new(gxrom::new(info)),
        67 | 68 => Box::new(sunsoft::Sunsoft::new(info)),
        69 => Box::new(fme7::Fme7::new(info)),
        71 => Box::new(camerica::new(info)),
        72 | 77 | 86 | 92 | 93 | 96 | 156 => Box::new(pattern_latches::PatternBoard::new(info)),
        73 | 75 => Box::new(vrc13::Vrc13::new(info)),
        99 => Box::new(vs_system::MainBoard::new(info)),
        206 => match vs_system::Protected108::new(info) {
            Some(board) => Box::new(board),
            None => Box::new(mmc3::Mmc3::new(info)),
        },
        37 | 47 | 76 | 88 | 95 | 118 | 119 | 154 | 189 => Box::new(mmc3::Mmc3::new(info)),
        79 | 146 => Box::new(nina::new(info)),
        80 | 82 | 207 => Box::new(taito::X1::new(info)),
        85 => Box::new(vrc7::Vrc7::new(info)),
        141 | 147 | 150 | 243 => Box::new(sachen::Sachen::new(info)),
        168 => Box::new(racermate::Racermate::new(info)),
        185 => Box::new(cnrom::Protected::new(info)),
        188 => Box::new(karaoke::Karaoke::new(info)),
        193 => Box::new(tc112::new(info)),
        224 | 268 => Box::new(aa6023::Aa6023::new(info).ok_or(unsupported)?),
        234 => Box::new(maxi15::Maxi15::new(info)),
        246 => Box::new(cne::Cne::new(info)),
        256 if info.submapper == 0 => Box::new(onebus::OneBus::new(info)),
        _ => return Err(unsupported),
    };
    Ok(m)
}
