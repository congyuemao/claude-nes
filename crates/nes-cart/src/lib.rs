//! NES cartridge support: ROM parsing, shared bank-mapping memory, and board (mapper)
//! implementations.

pub mod base;
pub mod byte_array;
pub mod db;
pub mod fds;
pub mod mapper;
pub mod mappers;
pub mod refusal;
pub mod rom;
pub mod vs;

pub use base::{CartBase, NtSource};
pub use mapper::{BatteryFit, Hooks, Mapper, PpuSync};
pub use mappers::{create as create_mapper, CartError, SUPPORTED};
pub use refusal::Refusal;
pub use rom::{parse as parse_rom, ConsoleType, Mirroring, RomError, RomInfo, Timing};
pub use vs::{VsPpu, VsProtection, VsSystem};

/// Parse a ROM image and build its mapper in one step.
pub fn load(data: &[u8]) -> Result<(RomInfo, Box<dyn Mapper>), Refusal> {
    load_as(data, false)
}

/// [`load`], taking the game for a European one if its header leaves that
/// open: iNES 1.0 headers rarely say, only NES 2.0 ones have to. The arcade
/// cabinets were the same everywhere.
pub fn load_as(data: &[u8], european: bool) -> Result<(RomInfo, Box<dyn Mapper>), Refusal> {
    if fds::is_disk_image(data) {
        return Err(Refusal::NeedsFdsBios);
    }
    let mut info = parse_rom(data).map_err(|e| Refusal::unreadable(data, e))?;
    let cabinet = matches!(info.console_type, ConsoleType::VsSystem(_));
    if european && !info.nes2 && info.timing == Timing::Ntsc && !cabinet {
        info.timing = Timing::Pal;
    }
    if let Some(refusal) = Refusal::of_console(&info) {
        return Err(refusal);
    }
    let mapper = mappers::create_with_header(&info, data[6]).map_err(|e| Refusal::of_board(&info, e))?;
    // A short file is padded with $FF. Most of them lack pictures and start
    // all the same; without a reset vector there is nothing to start.
    let expected = rom::declared_file_size(data);
    if data.len() < expected && [0xFFFC, 0xFFFD].map(|a| mapper.cpu_peek(a)) == [0xFF; 2] {
        return Err(Refusal::Truncated { expected, found: data.len() });
    }
    Ok((info, mapper))
}
