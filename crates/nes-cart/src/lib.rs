//! NES cartridge support: ROM parsing, shared bank-mapping memory, and board (mapper)
//! implementations.

pub mod base;
pub mod byte_array;
pub mod db;
pub mod fds;
pub mod mapper;
pub mod mappers;
pub mod rom;

pub use base::{CartBase, NtSource};
pub use mapper::{BatteryFit, Hooks, Mapper, PpuSync};
pub use mappers::{create as create_mapper, CartError, SUPPORTED};
pub use rom::{parse as parse_rom, ConsoleType, Mirroring, RomError, RomInfo, Timing};

/// Parse a ROM image and build its mapper in one step.
pub fn load(data: &[u8]) -> Result<(RomInfo, Box<dyn Mapper>), String> {
    load_as(data, false)
}

/// [`load`], taking the game for a European one if its header leaves that
/// open: iNES 1.0 headers rarely say, only NES 2.0 ones have to.
pub fn load_as(data: &[u8], european: bool) -> Result<(RomInfo, Box<dyn Mapper>), String> {
    if fds::is_disk_image(data) {
        return Err("This is a Famicom Disk System image. It needs the FDS BIOS (disksys.rom).".into());
    }
    let mut info = parse_rom(data).map_err(|e| e.to_string())?;
    if european && !info.nes2 && info.timing == Timing::Ntsc {
        info.timing = Timing::Pal;
    }
    let mapper = mappers::create_with_header(&info, data[6]).map_err(|e| e.to_string())?;
    Ok((info, mapper))
}
