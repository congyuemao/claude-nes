//! iNES / NES 2.0 ROM image parsing.
//!
//! Reference: https://www.nesdev.org/wiki/INES and https://www.nesdev.org/wiki/NES_2.0

use std::fmt;

use crate::vs::VsSystem;

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mirroring {
    Horizontal,
    Vertical,
    SingleScreenA,
    SingleScreenB,
    FourScreen,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Timing {
    Ntsc,
    Pal,
    Multi,
    Dendy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConsoleType {
    Nes,
    VsSystem(VsSystem),
    Playchoice10,
    Extended(u8),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RomError {
    TooShort,
    BadMagic,
    /// The file ends inside the program. Sizes of the whole file.
    Truncated { expected: usize, actual: usize },
    /// The header declares more than `MAX_ROM_BYTES`.
    ImpossibleSize,
    /// The header declares no PRG ROM.
    NoProgram,
}

impl fmt::Display for RomError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RomError::TooShort => write!(f, "file too short to be an NES ROM"),
            RomError::BadMagic => write!(f, "not an iNES file (missing NES<1A> header)"),
            RomError::Truncated { expected, actual } => {
                write!(f, "ROM data truncated: header declares {expected} bytes, file has {actual}")
            }
            RomError::ImpossibleSize => write!(f, "absurd ROM size in header"),
            RomError::NoProgram => write!(f, "no PRG ROM"),
        }
    }
}

impl std::error::Error for RomError {}

#[derive(Clone, Debug)]
pub struct RomInfo {
    pub mapper: u16,
    pub submapper: u8,
    pub mirroring: Mirroring,
    pub battery: bool,
    pub trainer: Option<Vec<u8>>,
    pub prg_rom: Vec<u8>,
    pub chr_rom: Vec<u8>,
    /// Volatile PRG RAM size in bytes.
    pub prg_ram_size: usize,
    /// Battery-backed PRG RAM size in bytes.
    pub prg_nvram_size: usize,
    pub chr_ram_size: usize,
    pub chr_nvram_size: usize,
    pub timing: Timing,
    pub console_type: ConsoleType,
    pub nes2: bool,
    pub misc_rom: Vec<u8>,
    /// CRC32 of PRG ROM followed by CHR ROM (used for game database lookups).
    pub crc32: u32,
    /// The `crc32` of the same game in another kind of file: a disk image with
    /// a header instead of one without, or the other way round.
    pub twin_crc32: Option<u32>,
    /// Notes about header problems that were tolerated while parsing.
    pub warnings: Vec<String>,
    /// The one warning that the player should see: part of the game is missing.
    pub damage: Option<String>,
}

const ASSUMED_PRG_NVRAM: &str = "battery flag set but no PRG NVRAM size; assuming 8 KiB";
pub(crate) const BATTERY_NOT_IN_HEADER: &str = "the header does not mention the battery";

impl RomInfo {
    /// Total PRG RAM (volatile + battery) a mapper should allocate.
    pub fn total_prg_ram(&self) -> usize {
        self.prg_ram_size + self.prg_nvram_size
    }
    /// Distinguish an empty NES 2.0 RAM field from the generic parser fallback
    /// on boards which can put the battery on internal chip RAM alone.
    pub(crate) fn declared_prg_ram(&self) -> usize {
        if self.nes2 && self.warnings.iter().any(|warning| warning == ASSUMED_PRG_NVRAM) {
            0
        } else {
            self.total_prg_ram()
        }
    }
    /// The file itself says that there is a battery, not only our database.
    pub(crate) fn header_names_battery(&self) -> bool {
        self.battery && !self.warnings.iter().any(|warning| warning == BATTERY_NOT_IN_HEADER)
    }
    pub fn total_chr_ram(&self) -> usize {
        self.chr_ram_size + self.chr_nvram_size
    }
}

/// Largest PRG+CHR size we accept (real boards stay far below this).
pub const MAX_ROM_BYTES: u64 = 64 * 1024 * 1024;

/// Returns `usize::MAX` for sizes that cannot be valid (checked arithmetic, so a
/// malformed header can never overflow on 32-bit targets such as wasm32).
fn nes2_rom_size(lsb: u8, msb_nibble: u8, unit: usize) -> usize {
    let bytes: u64 = if msb_nibble == 0x0F {
        // Exponent-multiplier notation: EEEEEEMM
        let exp = (lsb >> 2) as u32;
        let mul = (lsb & 3) as u64 * 2 + 1;
        match 1u64.checked_shl(exp).and_then(|v| v.checked_mul(mul)) {
            Some(v) => v,
            None => return usize::MAX,
        }
    } else {
        (((msb_nibble as u64) << 8) | lsb as u64) * unit as u64
    };
    if bytes > MAX_ROM_BYTES {
        usize::MAX
    } else {
        bytes as usize
    }
}

fn is_nes2(header: &[u8]) -> bool {
    header[7] & 0x0C == 0x08
}

/// The PRG and CHR ROM sizes in the header (`usize::MAX`: impossible).
fn declared_sizes(header: &[u8]) -> (usize, usize) {
    // iNES 1.0 is the case without the high bits.
    let high = if is_nes2(header) { header[9] } else { 0 };
    (nes2_rom_size(header[4], high & 0x0F, 0x4000), nes2_rom_size(header[5], high >> 4, 0x2000))
}

/// How long the header (the first 16 bytes) says the file has to be.
pub(crate) fn declared_file_size(header: &[u8]) -> usize {
    let (prg_size, chr_size) = declared_sizes(header);
    let trainer = if header[6] & 0x04 != 0 { 512 } else { 0 };
    16usize.saturating_add(trainer).saturating_add(prg_size).saturating_add(chr_size)
}

fn shift_size(shift: u8) -> usize {
    if shift == 0 {
        0
    } else {
        64usize << shift
    }
}

/// iNES 1.0 counts PRG ROM in 16 KiB units, so it cannot describe an NROM board
/// fitted with a single 8 KiB PRG ROM (Galaxian, for one), which the board mirrors
/// through all of $8000-$FFFF. Such dumps are often 8 KiB PRG followed by 8 KiB CHR
/// under a header claiming one 16 KiB PRG bank and either no CHR or an 8 KiB CHR
/// ROM that then looks missing. Read as declared, the CPU vectors come from the CHR
/// data. NROM has nothing but ROM to start from (RAM is undefined at power-on), so
/// its reset vector points into $8000-$FFFF: take the 8 KiB reading only when the
/// declared layout's vector does not and the 8 KiB layout's does.
fn is_nrom_8k_prg(mapper: u16, h: &[u8], rom: &[u8]) -> bool {
    let reset_vector = |end: usize| u16::from_le_bytes([rom[end - 4], rom[end - 3]]);
    mapper == 0
        && h[4] == 1
        && h[5] <= 1
        && rom.len() == 0x4000
        && reset_vector(0x4000) < 0x8000
        && reset_vector(0x2000) >= 0x8000
}

pub fn parse(data: &[u8]) -> Result<RomInfo, RomError> {
    if data.len() < 16 {
        return Err(RomError::TooShort);
    }
    if &data[0..4] != b"NES\x1A" {
        return Err(RomError::BadMagic);
    }
    let h = &data[0..16];
    let mut warnings = Vec::new();
    let nes2 = is_nes2(h);

    let flags6 = h[6];
    let flags7 = h[7];
    let has_trainer = flags6 & 0x04 != 0;
    let battery = flags6 & 0x02 != 0;
    let four_screen = flags6 & 0x08 != 0;
    let mut mirroring = if four_screen {
        Mirroring::FourScreen
    } else if flags6 & 0x01 != 0 {
        Mirroring::Vertical
    } else {
        Mirroring::Horizontal
    };

    let mut mapper: u16;
    let mut submapper = 0u8;
    let (mut prg_size, mut chr_size) = declared_sizes(h);
    let mut prg_ram_size;
    let mut prg_nvram_size = 0;
    let mut chr_ram_size;
    let mut chr_nvram_size = 0;
    let timing;
    let console_type;

    if nes2 {
        mapper = ((flags6 >> 4) as u16) | ((flags7 & 0xF0) as u16) | (((h[8] & 0x0F) as u16) << 8);
        submapper = h[8] >> 4;
        prg_ram_size = shift_size(h[10] & 0x0F);
        prg_nvram_size = shift_size(h[10] >> 4);
        chr_ram_size = shift_size(h[11] & 0x0F);
        chr_nvram_size = shift_size(h[11] >> 4);
        timing = match h[12] & 3 {
            0 => Timing::Ntsc,
            1 => Timing::Pal,
            2 => Timing::Multi,
            _ => Timing::Dendy,
        };
        console_type = match flags7 & 3 {
            0 => ConsoleType::Nes,
            1 => ConsoleType::VsSystem(VsSystem::from_header(h[13], h[15])),
            2 => ConsoleType::Playchoice10,
            // The extended types start with the same three.
            _ => match h[13] & 0x0F {
                0 => ConsoleType::Nes,
                1 => ConsoleType::VsSystem(VsSystem::PLAIN),
                2 => ConsoleType::Playchoice10,
                other => ConsoleType::Extended(other),
            },
        };
    } else {
        // Archaic / iNES 1.0. Many old dumps have garbage ("DiskDude!") in bytes 7-15;
        // if bytes 12-15 are not zero, ignore the upper mapper nibble from byte 7.
        let dirty = h[12..16].iter().any(|&b| b != 0);
        mapper = (flags6 >> 4) as u16;
        if dirty {
            warnings.push("dirty iNES header: ignored byte 7 upper mapper nibble".to_string());
        } else {
            mapper |= (flags7 & 0xF0) as u16;
        }
        // iNES 1.0: byte 8 gives PRG RAM in 8 KiB units on clean headers (0 means 8 KiB,
        // the de-facto default; dirty headers can't be trusted).
        prg_ram_size = if !dirty && h[8] != 0 { h[8] as usize * 0x2000 } else { 0x2000 };
        if battery {
            prg_nvram_size = prg_ram_size;
            prg_ram_size = 0;
        }
        chr_ram_size = if chr_size == 0 { 0x2000 } else { 0 };
        timing = if !dirty && (h[9] & 1) != 0 { Timing::Pal } else { Timing::Ntsc };
        console_type = if !dirty && (flags7 & 1) != 0 {
            ConsoleType::VsSystem(VsSystem::PLAIN)
        } else if !dirty && (flags7 & 2) != 0 {
            ConsoleType::Playchoice10
        } else {
            ConsoleType::Nes
        };
    }

    if prg_size == usize::MAX
        || chr_size == usize::MAX
        || (prg_size as u64 + chr_size as u64) > MAX_ROM_BYTES
    {
        return Err(RomError::ImpossibleSize);
    }

    if prg_size == 0 {
        return Err(RomError::NoProgram);
    }
    let expected = declared_file_size(h);
    let mut offset = 16usize;
    let trainer = if has_trainer {
        let t = data.get(offset..offset + 512).map(|s| s.to_vec());
        if t.is_none() {
            return Err(RomError::Truncated { expected, actual: data.len() });
        }
        offset += 512;
        t
    } else {
        None
    };

    let available = data.len().saturating_sub(offset);
    if !nes2 && is_nrom_8k_prg(mapper, h, &data[offset..]) {
        prg_size = 0x2000;
        chr_size = 0x2000;
        chr_ram_size = 0;
        warnings.push("iNES header declares 16 KiB PRG; image is 8 KiB PRG + 8 KiB CHR".into());
    }
    let mut prg_rom;
    let mut chr_rom;
    // Size of a CHR ROM smaller than the header says but complete.
    let mut whole_chr = None;
    if available >= prg_size + chr_size {
        prg_rom = data[offset..offset + prg_size].to_vec();
        offset += prg_size;
        chr_rom = data[offset..offset + chr_size].to_vec();
        offset += chr_size;
    } else {
        // Truncated dump. Tolerate it if at least some PRG is present: pad with $FF.
        if available < 0x2000.min(prg_size) {
            return Err(RomError::Truncated { expected, actual: data.len() });
        }
        warnings.push(format!(
            "file truncated: header declares {} bytes of PRG+CHR, only {} present",
            prg_size + chr_size,
            available
        ));
        let p = available.min(prg_size);
        prg_rom = data[offset..offset + p].to_vec();
        prg_rom.resize(prg_size, 0xFF);
        offset += p;
        let c = data.len().saturating_sub(offset).min(chr_size);
        chr_rom = data[offset..offset + c].to_vec();
        chr_rom.resize(chr_size, 0xFF);
        if !nes2 && c >= 0x2000 && c < chr_size && c.is_power_of_two() {
            whole_chr = Some(c);
        }
        offset += c;
    }

    // Released saves use the CRC of whole pages padded with $FF.
    if prg_rom.len() % 0x2000 != 0 {
        let padded = (prg_rom.len() + 0x1FFF) & !0x1FFF;
        prg_rom.resize(padded, 0xFF);
        if prg_size >= 0x2000 {
            warnings.push("PRG size not a multiple of 8 KiB; padded".into());
        }
    }
    if !chr_rom.is_empty() && chr_rom.len() % 0x400 != 0 {
        let padded = (chr_rom.len() + 0x3FF) & !0x3FF;
        chr_rom.resize(padded, 0xFF);
    }

    let misc_rom = data.get(offset..).map(|s| s.to_vec()).unwrap_or_default();

    if nes2 && chr_rom.is_empty() && chr_ram_size == 0 && chr_nvram_size == 0 {
        // Header says no CHR at all; give 8 KiB CHR RAM so the cart can still work.
        chr_ram_size = 0x2000;
        warnings.push("NES 2.0 header has no CHR ROM or RAM; assuming 8 KiB CHR RAM".into());
    }
    if nes2 && prg_ram_size == 0 && prg_nvram_size == 0 && battery {
        prg_nvram_size = 0x2000;
        warnings.push(ASSUMED_PRG_NVRAM.into());
    }
    if !nes2 && prg_ram_size == 0 && prg_nvram_size == 0 {
        prg_ram_size = 0x2000;
    }

    // iNES 1.0 mapper 88 with the four-screen bit is the NAMCOT-3453 board (mapper 154,
    // used only by Devil Man). No mapper 88 board carries the extra nametable RAM, so the
    // bit cannot be literal. The one board of this family whose nametables are not
    // soldered H or V is 3453, where the game selects one-screen mirroring with bit 6
    // of every $8000-$FFFF write, which an iNES 1.0 header cannot express.
    if !nes2 && mapper == 88 && four_screen {
        mapper = 154;
        mirroring = Mirroring::SingleScreenA;
        warnings.push("mapper 88 with four-screen bit: using mapper 154 (NAMCOT-3453)".into());
    }

    let checksum = |chr: &[u8]| {
        let mut crc = Crc32::new();
        crc.update(&prg_rom);
        crc.update(chr);
        crc.finish()
    };
    let crc32 = checksum(&chr_rom);
    // Known images are listed by the data they really have. Quick saves go by `crc32`.
    let known_as = whole_chr.map_or(crc32, |size| checksum(&chr_rom[..size]));

    // Where the file ends at a chip size, it is the header that is wrong (Famicom Wars,
    // Yoshi and others claim twice their CHR ROM). The board does not decode the missing
    // address line, so the banks above repeat the ones below.
    if let Some(size) = whole_chr {
        for i in size..chr_rom.len() {
            chr_rom[i] = chr_rom[i - size];
        }
        warnings.push(format!("CHR ROM is {} KiB; its banks repeat", size / 1024));
    }

    // A sub-page device mirrors within its window. Keep the padding out of the map.
    if prg_size < 0x2000 {
        prg_rom.truncate(prg_size);
    }
    if chr_size < 0x400 {
        chr_rom.truncate(chr_size);
    }

    let mut info = RomInfo {
        mapper,
        submapper,
        mirroring,
        battery,
        trainer,
        prg_rom,
        chr_rom,
        prg_ram_size,
        prg_nvram_size,
        chr_ram_size,
        chr_nvram_size,
        timing,
        console_type,
        nes2,
        misc_rom,
        crc32,
        twin_crc32: None,
        warnings,
        damage: None,
    };
    crate::db::apply(&mut info, known_as);
    crate::vs::identify(&mut info);
    Ok(info)
}

/// Minimal CRC-32 (IEEE 802.3) implementation.
pub struct Crc32 {
    table: [u32; 256],
    value: u32,
}

impl Crc32 {
    pub fn new() -> Self {
        let mut table = [0u32; 256];
        for (i, entry) in table.iter_mut().enumerate() {
            let mut c = i as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            }
            *entry = c;
        }
        Crc32 { table, value: 0xFFFF_FFFF }
    }
    pub fn update(&mut self, data: &[u8]) {
        let mut c = self.value;
        for &b in data {
            c = self.table[((c ^ b as u32) & 0xFF) as usize] ^ (c >> 8);
        }
        self.value = c;
    }
    pub fn finish(&self) -> u32 {
        self.value ^ 0xFFFF_FFFF
    }
}

impl Default for Crc32 {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(prg: u8, chr: u8, f6: u8, f7: u8) -> Vec<u8> {
        let mut v = vec![b'N', b'E', b'S', 0x1A, prg, chr, f6, f7, 0, 0, 0, 0, 0, 0, 0, 0];
        v.resize(16 + prg as usize * 0x4000 + chr as usize * 0x2000, 0);
        v
    }

    #[test]
    fn parses_basic_ines() {
        let rom = parse(&header(2, 1, 0x11, 0x00)).unwrap();
        assert_eq!(rom.mapper, 1);
        assert_eq!(rom.prg_rom.len(), 0x8000);
        assert_eq!(rom.chr_rom.len(), 0x2000);
        assert_eq!(rom.mirroring, Mirroring::Vertical);
        assert!(!rom.nes2);
    }

    #[test]
    fn dirty_header_ignores_high_nibble() {
        let mut h = header(1, 1, 0x40, 0x40);
        h[12..16].copy_from_slice(b"Dude");
        let rom = parse(&h).unwrap();
        assert_eq!(rom.mapper, 4);
    }

    #[test]
    fn malformed_headers_are_rejected_not_panicking() {
        // Trainer flag with no trainer bytes.
        let mut h = vec![b'N', b'E', b'S', 0x1A, 1, 0, 0x04, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        assert!(parse(&h).is_err());
        // NES 2.0 exponent notation with an absurd exponent (2^63 * 3).
        h[6] = 0;
        h[7] = 0x08;
        h[4] = 0xFF;
        h[9] = 0x0F;
        assert!(parse(&h).is_err());
        // Tiny file declaring 4 MiB of PRG: tolerated as a truncated dump only up to the cap.
        let mut t = vec![b'N', b'E', b'S', 0x1A, 0xFF, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        t.resize(16 + 0x4000, 0);
        let _ = parse(&t);
    }

    #[test]
    fn ines_byte8_prg_ram_size() {
        let mut h = header(2, 1, 0x10, 0x00);
        h[8] = 4;
        assert_eq!(parse(&h).unwrap().total_prg_ram(), 0x8000);
    }

    #[test]
    fn ines_nrom_with_8k_prg_and_8k_chr_in_a_16k_image() {
        // 8 KiB PRG (reset vector $E000) followed by 8 KiB CHR whose last bytes
        // would read as a reset vector of $2010. Both header shapes seen on such
        // dumps: 16 KiB PRG + CHR RAM, and 16 KiB PRG + 8 KiB CHR (8 KiB short).
        let mut image = vec![b'N', b'E', b'S', 0x1A, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        image.resize(16 + 0x4000, 0x55);
        image[16 + 0x1FFC..16 + 0x1FFE].copy_from_slice(&[0x00, 0xE0]);
        image[16 + 0x3FFC..16 + 0x3FFE].copy_from_slice(&[0x10, 0x20]);
        for chr in [0, 1] {
            image[5] = chr;
            let rom = parse(&image).unwrap();
            assert_eq!(rom.prg_rom.len(), 0x2000);
            assert_eq!(rom.chr_rom.len(), 0x2000);
            assert_eq!(rom.total_chr_ram(), 0);
            assert_eq!(rom.chr_rom[0x1FFC], 0x10);
        }
        // A real 16 KiB NROM image with CHR RAM keeps its declared layout.
        image[5] = 0;
        image[16 + 0x3FFC..16 + 0x3FFE].copy_from_slice(&[0x00, 0xC0]);
        let rom = parse(&image).unwrap();
        assert_eq!(rom.prg_rom.len(), 0x4000);
        assert_eq!(rom.total_chr_ram(), 0x2000);
        // NES 2.0 headers are taken as written.
        image[7] = 0x08;
        image[16 + 0x3FFC..16 + 0x3FFE].copy_from_slice(&[0x10, 0x20]);
        assert_eq!(parse(&image).unwrap().prg_rom.len(), 0x4000);
    }

    #[test]
    fn ines_mapper88_with_four_screen_bit_is_namcot_3453() {
        // Devil Man's header: flags 6 = $89 (mapper low nibble 8, four-screen), flags 7 = $50.
        let rom = parse(&header(2, 2, 0x89, 0x50)).unwrap();
        assert_eq!((rom.mapper, rom.mirroring), (154, Mirroring::SingleScreenA));
        let mut cart = crate::mappers::create(&rom).unwrap();
        cart.cpu_write(0x8000, 0x40);
        assert_eq!(cart.base().mirroring, Mirroring::SingleScreenB);
        // Without the four-screen bit, or with a NES 2.0 header, mapper 88 stays.
        assert_eq!(parse(&header(2, 2, 0x81, 0x50)).unwrap().mapper, 88);
        let nes2 = parse(&header(2, 2, 0x89, 0x58)).unwrap();
        assert_eq!((nes2.mapper, nes2.mirroring), (88, Mirroring::FourScreen));
    }

    #[test]
    fn exponent_roms_mirror_below_a_page_but_keep_the_padded_crc() {
        let mut image = header(0, 0, 0, 8);
        image[4] = (8 << 2) | 1; // 768 bytes
        image[5] = (7 << 2) | 1; // 384 bytes
        image[9] = 0xff;
        image.resize(16 + 768 + 384, 0);
        image[16 + 17] = 0xa5;
        image[16 + 768 + 3] = 0x7e;
        let mut legacy = Crc32::new();
        legacy.update(&image[16..16 + 768]);
        legacy.update(&[0xff; 8192 - 768]);
        legacy.update(&image[16 + 768..]);
        legacy.update(&[0xff; 1024 - 384]);
        let info = parse(&image).unwrap();
        assert_eq!(info.crc32, legacy.finish());
        let base = crate::CartBase::new(&info);
        assert_eq!(base.read_prg(0x8000 + 768 + 17), 0xa5);
        assert_eq!(base.read_chr(384 + 3), 0x7e);
    }

    #[test]
    fn a_header_that_claims_too_much_chr_gives_repeating_banks() {
        // 32 KiB PRG and a complete 16 KiB CHR ROM under a header saying 64 KiB.
        let mut image = header(2, 8, 0x30, 0);
        image.truncate(16 + 0x8000 + 0x4000);
        for (i, byte) in image[16 + 0x8000..].iter_mut().enumerate() {
            *byte = (i / 0x400) as u8;
        }
        let mut padded = image[16..].to_vec();
        padded.resize(0x8000 + 0x10000, 0xFF);
        let mut crc = Crc32::new();
        crc.update(&padded);
        let rom = parse(&image).unwrap();
        let pages = |rom: &RomInfo| rom.chr_rom.chunks(0x400).map(|page| page[0]).collect::<Vec<_>>();
        assert_eq!(pages(&rom), (0..64).map(|page| page % 16).collect::<Vec<u8>>());
        // Quick saves of released versions carry the checksum with the padding.
        assert_eq!(rom.crc32, crc.finish());

        // A dump cut off in the middle of a chip is padded, and so is one with a NES 2.0
        // header, which is taken at its word.
        image.truncate(16 + 0x8000 + 0x3000);
        assert_eq!(pages(&parse(&image).unwrap())[11..14], [11, 0xFF, 0xFF]);
        image.truncate(16 + 0x8000 + 0x2000);
        assert_eq!(pages(&parse(&image).unwrap())[7..10], [7, 0, 1]);
        image[7] = 8;
        assert_eq!(pages(&parse(&image).unwrap())[7..10], [7, 0xFF, 0xFF]);
    }

    #[test]
    fn crc_known_value() {
        let mut c = Crc32::new();
        c.update(b"123456789");
        assert_eq!(c.finish(), 0xCBF4_3926);
    }
}
