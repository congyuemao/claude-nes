//! `.fds` disk images: sides, and the magnetic surface the drive reads.

use super::Fds;
use crate::rom::Crc32;
use crate::{ConsoleType, Mapper, Mirroring, RomInfo, Timing};

/// Bytes per side in an `.fds` image.
pub(crate) const SIDE_BYTES: usize = 65500;
/// Zero bits before the first block, and between blocks, in bytes.
pub(super) const LEAD_IN: usize = 28300 / 8;
pub(super) const BLOCK_GAP: usize = 976 / 8;

/// An `.fds` image, with or without its 16-byte `FDS\x1a` header, or a raw
/// side starting with the disk info block.
pub fn is_disk_image(data: &[u8]) -> bool {
    data.starts_with(b"FDS\x1a") || starts_with_info_block(data)
}

/// Block 1 of a side: the disk info block, starting `01 "*NINTENDO-HVC*"`.
fn starts_with_info_block(side: &[u8]) -> bool {
    side.len() > 15 && side[0] == 1 && &side[1..15] == b"*NINTENDO-HVC*"
}

/// The sides of an `.fds` image.
pub(super) fn disk_sides(data: &[u8]) -> Result<Vec<&[u8]>, String> {
    let body = if data.starts_with(b"FDS\x1a") { data.get(16..).unwrap_or(&[]) } else { data };
    let sides: Vec<&[u8]> = body
        .chunks(SIDE_BYTES)
        .take_while(|side| starts_with_info_block(side))
        .collect();
    if sides.is_empty() {
        return Err("Not a Famicom Disk System image (no disk info block)".into());
    }
    Ok(sides)
}

/// One side as the head sees it: a lead-in gap, then for each block a start
/// mark, the block, a CRC (reported good by the drive) and a gap.
pub(super) fn surface(side: &[u8]) -> Vec<u8> {
    let mut out = vec![0; LEAD_IN];
    let (mut i, mut file_size) = (0, 0);
    while i < side.len() {
        let len = match side[i] {
            1 => 56,
            2 => 2,
            3 => 16,
            4 => 1 + file_size,
            _ => break,
        };
        let block = &side[i..(i + len).min(side.len())];
        if block[0] == 3 && block.len() >= 15 {
            file_size = usize::from(block[13]) | usize::from(block[14]) << 8;
        }
        out.push(0x80);
        out.extend_from_slice(block);
        out.extend_from_slice(&[0x4d, 0x62]);
        out.resize(out.len() + BLOCK_GAP, 0);
        i += len;
    }
    out
}

/// Build the console-side description and the board for a disk image.
pub fn load(image: &[u8], bios: &[u8]) -> Result<(RomInfo, Box<dyn Mapper>), String> {
    if bios.len() != 0x2000 {
        return Err(format!("The FDS BIOS (disksys.rom) must be 8192 bytes, not {}", bios.len()));
    }
    let sides = disk_sides(image)?;
    let mut crc = Crc32::new();
    crc.update(image);
    let info = RomInfo {
        mapper: 20,
        submapper: 0,
        mirroring: Mirroring::Horizontal,
        battery: false,
        trainer: None,
        prg_rom: bios.to_vec(),
        chr_rom: Vec::new(),
        prg_ram_size: 0x8000,
        prg_nvram_size: 0,
        chr_ram_size: 0x2000,
        chr_nvram_size: 0,
        timing: Timing::Ntsc,
        console_type: ConsoleType::Nes,
        nes2: false,
        misc_rom: Vec::new(),
        crc32: crc.finish(),
        warnings: Vec::new(),
    };
    let fds = Fds::new(&info, &sides);
    Ok((info, Box::new(fds)))
}

