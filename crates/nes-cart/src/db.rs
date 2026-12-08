//! Header-correction database.
//!
//! Plain iNES headers cannot express many board details (chip revisions, submappers, RAM
//! sizes), and many dumps carry wrong headers. Like other emulators (Mesen's game DB,
//! NewRisingSun's NES 2.0 database) we correct known images by the CRC32 of their PRG+CHR
//! data. NES 2.0 headers are authoritative and never overridden.
//!
//! Entries are only added for images whose correct values are documented; each entry says
//! where the information comes from.

use crate::rom::RomInfo;

pub struct Fix {
    /// CRC32 of PRG ROM followed by CHR ROM (`RomInfo::crc32`).
    pub crc32: u32,
    pub mapper: Option<u16>,
    pub submapper: Option<u8>,
    pub note: &'static str,
}

pub const FIXES: &[Fix] = &[
    // blargg's MMC3 test ROMs for the older chip revisions. Their iNES headers say mapper 4
    // and cannot name the revision; the readmes state which chip each one targets.
    Fix {
        crc32: 0xF312_D1DE,
        mapper: None,
        submapper: Some(4),
        note: "mmc3_irq_tests/5.MMC3_rev_A.nes: MMC3A (old IRQ behaviour)",
    },
    Fix {
        crc32: 0x633A_FE6F,
        mapper: None,
        submapper: Some(4),
        note: "mmc3_test_2/6-MMC3_alt.nes: MMC3A (old IRQ behaviour)",
    },
    Fix {
        crc32: 0xA512_BDF6,
        mapper: None,
        submapper: Some(1),
        note: "mmc3_test/6-MMC6.nes: MMC6",
    },
];

/// Apply a correction to an iNES (not NES 2.0) image if one is known.
pub fn apply(info: &mut RomInfo) -> Option<&'static Fix> {
    if info.nes2 {
        return None;
    }
    let fix = FIXES.iter().find(|f| f.crc32 == info.crc32)?;
    if let Some(m) = fix.mapper {
        info.mapper = m;
    }
    if let Some(s) = fix.submapper {
        info.submapper = s;
    }
    info.warnings.push(format!("header corrected from database: {}", fix.note));
    Some(fix)
}
