//! Board implementations and the mapper factory.
//!
//! To add a board: create `src/mappers/<name>.rs` implementing `Mapper`, declare the module
//! below, and add its iNES number(s) to `create` and `SUPPORTED`.

use crate::mapper::Mapper;
use crate::rom::{Mirroring, RomInfo};

mod action53;
mod axrom;
mod bnrom;
mod camerica;
mod cnrom;
mod color_dreams;
mod cprom;
mod discrete;
mod gxrom;
mod j87;
mod mmc1;
mod mmc2;
mod mmc3;
mod nina;
pub mod nrom;
mod unrom512;
mod uxrom;
mod taito;
mod rambo;
mod a12;
mod sunsoft;
mod vrc13;
mod irem;
mod jaleco;
mod bandai;
mod vrc7;
mod mmc5;
mod mmc5_audio;
mod namco163;
mod fme7;
mod vrc6;
mod vrc;

#[cfg(test)]
mod tests;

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
    0, 1, 2, 3, 4, 5, 7, 9, 10, 11, 13, 16, 18, 19, 21, 22, 23, 24, 25, 26, 28, 30, 32, 33, 34,
    48, 64, 65, 66, 67, 68, 69, 71, 73, 75, 76, 79, 80, 82, 85, 87, 88, 94, 95, 118, 119, 140,
    153, 154, 157, 159, 180, 185, 206, 207, 210,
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
    let m: Box<dyn Mapper> = match info.mapper {
        0 => Box::new(nrom::Nrom::new(info)),
        1 => Box::new(mmc1::Mmc1::new(info)),
        2 | 94 | 180 => Box::new(uxrom::new(info)),
        3 => Box::new(cnrom::new(info)),
        4 if matches!(info.submapper, 0 | 1 | 2 | 4) => Box::new(mmc3::Mmc3::new(info)),
        7 => Box::new(axrom::new(info)),
        9 | 10 => Box::new(mmc2::LatchBoard::new(info)),
        11 => Box::new(color_dreams::new(info)),
        13 => Box::new(cprom::new(info)),
        28 => Box::new(action53::Action53::new(info)),
        30 => Box::new(unrom512::Unrom512::new(info, flags6 & 9 == 9)),
        34 => Box::new(bnrom::new(info)),
        66 | 140 => Box::new(gxrom::new(info)),
        71 => Box::new(camerica::new(info)),
        79 => Box::new(nina::new(info)),
        87 => Box::new(j87::new(info)),
        118 | 119 | 206 => Box::new(mmc3::Mmc3::new(info)),
        21 | 22 | 23 | 25 => Box::new(vrc::Vrc24::new(info)),
        24 | 26 => Box::new(vrc6::Vrc6::new(info)),
        69 => Box::new(fme7::Fme7::new(info)),
        19 | 210 => Box::new(namco163::Namco::new(info)),
        5 => Box::new(mmc5::Mmc5::new(info)),
        85 => Box::new(vrc7::Vrc7::new(info)),
        16 | 153 | 157 | 159 => Box::new(bandai::Bandai::new(info)),
        18 => Box::new(jaleco::Ss88006::new(info)),
        32 | 65 => Box::new(irem::Irem::new(info)),
        73 | 75 => Box::new(vrc13::Vrc13::new(info)),
        67 | 68 => Box::new(sunsoft::Sunsoft::new(info)),
        64 => Box::new(rambo::Rambo::new(info)),
        33 | 48 => Box::new(taito::Tc0190::new(info)),
        80 | 82 | 207 => Box::new(taito::X1::new(info)),
        76 | 88 | 95 | 154 => Box::new(mmc3::Mmc3::new(info)),
        185 => Box::new(cnrom::Protected::new(info)),
        _ => {
            return Err(CartError::UnsupportedMapper {
                mapper: info.mapper,
                submapper: info.submapper,
            })
        }
    };
    Ok(m)
}
