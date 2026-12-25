//! `.fds` disk images: sides, and the magnetic surface the drive reads.

use super::Fds;
use crate::rom::Crc32;
use crate::{ConsoleType, Mapper, Mirroring, RomInfo, Timing};

/// Bytes per side in an `.fds` image.
pub(crate) const SIDE_BYTES: usize = 65500;
const MAX_SIDES: usize = 16;
// Even 255 files with two gaps each fit comfortably below this.
const MAX_SURFACE: usize = 256 * 1024;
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

/// The header of an `.fds` image, if it has one, and its sides.
fn split_header(data: &[u8]) -> (Option<&[u8]>, &[u8]) {
    if data.starts_with(b"FDS\x1a") {
        let (header, body) = data.split_at(data.len().min(16));
        (Some(header), body)
    } else {
        (None, data)
    }
}

/// The sides of an `.fds` image, and what is wrong with it. A side that can't
/// be read keeps its place, as an empty one, if others come after it.
pub(super) fn disk_sides(data: &[u8]) -> Result<(Vec<&[u8]>, Option<String>), String> {
    let (header, body) = split_header(data);
    let chunks: Vec<&[u8]> = body.chunks(SIDE_BYTES).collect();
    let readable = |side: usize| chunks.get(side).is_some_and(|side| starts_with_info_block(side));
    let Some(last) = (0..chunks.len()).rfind(|&side| readable(side)).filter(|_| readable(0)) else {
        return Err("Not a Famicom Disk System image (no disk info block)".into());
    };
    if last >= MAX_SIDES {
        return Err("Too many FDS disk sides".into());
    }
    // A game that needs one side often comes with a second one that nobody
    // has ever written to (Tetris by BPS).
    let blank = |side: usize| side > last && chunks.get(side).is_some_and(|bytes| bytes.iter().all(|&byte| byte == bytes[0]));
    let count = chunks.len().max(header.and_then(|header| header.get(4)).map_or(0, |&count| count.into()));
    let bad: Vec<String> = (0..count).filter(|&side| !readable(side) && !blank(side)).take(MAX_SIDES).map(|side| (side + 1).to_string()).collect();
    let problem = (!bad.is_empty()).then(|| {
        let bad = bad.join(", ");
        format!(
            "This disk image is damaged or incomplete: of its {count} sides, side {bad} can't be read. \
             (磁碟文件损坏或不完整：共 {count} 面，第 {bad} 面读不出来。)"
        )
    });
    let sides = (0..=last).map(|side| if readable(side) { chunks[side] } else { &[] }).collect();
    Ok((sides, problem))
}

/// The checksum that the same disk has in the other kind of image: with the
/// header if this one has none, without it otherwise.
fn twin_crc32(data: &[u8]) -> u32 {
    let mut crc = Crc32::new();
    let (header, body) = split_header(data);
    if header.is_none() {
        let mut header = *b"FDS\x1a\0\0\0\0\0\0\0\0\0\0\0\0";
        header[4] = body.len().div_ceil(SIDE_BYTES) as u8;
        crc.update(&header);
    }
    crc.update(body);
    crc.finish()
}

/// Which game is on this surface: the maker and the three letters of its name
/// in the disk info block. Games save in files of their own and leave that alone.
pub(super) fn label(surface: &[u8]) -> Option<[u8; 4]> {
    let block = surface.get(LEAD_IN + 1..)?;
    starts_with_info_block(block).then(|| block[15..].first_chunk().copied()).flatten()
}

/// One side as the head sees it: a lead-in gap, then for each block a start
/// mark, the block, a CRC (reported good by the drive) and a gap.
pub(super) fn surface(side: &[u8]) -> Result<Vec<u8>, String> {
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
        let end = out.len().checked_add(block.len())
            .and_then(|n| n.checked_add(3 + BLOCK_GAP))
            .filter(|&n| n <= MAX_SURFACE)
            .ok_or("FDS surface too large")?;
        out.push(0x80);
        out.extend_from_slice(block);
        out.extend_from_slice(&[0x4d, 0x62]);
        out.resize(end, 0);
        i += len;
    }
    Ok(out)
}

/// All sides use the same stride, including short final sides.
pub(super) fn expand(sides: &[&[u8]]) -> Result<(Vec<u8>, usize), String> {
    let surfaces = sides.iter().map(|side| surface(side)).collect::<Result<Vec<_>, _>>()?;
    let side_len = surfaces.iter().map(Vec::len).max().unwrap_or(0).max(LEAD_IN + SIDE_BYTES);
    let size = side_len.checked_mul(sides.len())
        .filter(|&n| n <= MAX_SIDES * MAX_SURFACE)
        .ok_or("FDS disk too large")?;
    let mut disk = vec![0; size];
    for (dest, src) in disk.chunks_mut(side_len).zip(surfaces) {
        dest[..src.len()].copy_from_slice(&src);
    }
    Ok((disk, side_len))
}

/// Whether this file can be the BIOS at all: 8 KiB that the CPU, which finds
/// nothing else to run when the power comes on, can start in. It need not be a
/// known version.
pub fn can_be_bios(data: &[u8]) -> bool {
    data.len() == 0x2000 && u16::from_le_bytes([data[0x1ffc], data[0x1ffd]]) >= 0xe000
}

/// Build the console-side description and the board for a disk image.
pub fn load(image: &[u8], bios: &[u8]) -> Result<(RomInfo, Box<dyn Mapper>), String> {
    if bios.len() != 0x2000 {
        return Err(format!("The FDS BIOS (disksys.rom) must be 8192 bytes, not {}", bios.len()));
    }
    let (sides, damage) = disk_sides(image)?;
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
        twin_crc32: Some(twin_crc32(image)),
        warnings: damage.iter().cloned().collect(),
        damage,
    };
    let fds = Fds::new(&info, &sides)?;
    Ok((info, Box::new(fds)))
}

