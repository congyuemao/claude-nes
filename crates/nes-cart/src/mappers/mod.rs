//! Board implementations and the mapper factory.
//!
//! To add a board: create `src/mappers/<name>.rs` implementing `Mapper`, declare the module
//! below, and add its iNES number(s) to `create` and `SUPPORTED`.

use crate::mapper::Mapper;
use crate::rom::RomInfo;

pub mod nrom;

/// Mapper numbers this build supports (used for coverage reports).
pub const SUPPORTED: &[u16] = &[0];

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

pub fn create(info: &RomInfo) -> Result<Box<dyn Mapper>, CartError> {
    let m: Box<dyn Mapper> = match info.mapper {
        0 => Box::new(nrom::Nrom::new(info)),
        _ => {
            return Err(CartError::UnsupportedMapper { mapper: info.mapper, submapper: info.submapper })
        }
    };
    Ok(m)
}
