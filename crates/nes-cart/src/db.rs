//! Header-correction database.
//!
//! Plain iNES headers cannot express many board details (chip revisions, submappers, RAM
//! sizes), and many dumps carry wrong headers. Like other emulators (Mesen's game DB,
//! NewRisingSun's NES 2.0 database) we correct known images by the CRC32 of their PRG+CHR
//! data. NES 2.0 headers are authoritative and never overridden.
//!
//! Entries are only added for images whose correct values are documented; each entry says
//! where the information comes from.

use crate::rom::{Mirroring, RomInfo, Timing};

pub struct Fix {
    /// CRC32 of PRG ROM followed by CHR ROM (`RomInfo::crc32`).
    pub crc32: u32,
    pub mapper: Option<u16>,
    pub submapper: Option<u8>,
    /// The console it was made for. iNES 1.0 cannot name the PAL Famicom clones ("Dendy")
    /// at all, and its PAL bit is hardly ever set.
    pub timing: Option<Timing>,
    /// Plain and battery-backed PRG RAM in bytes. iNES 1.0 has one size for both, in units
    /// of 8 KiB, and hardly any dump fills it in.
    pub prg_ram: Option<(usize, usize)>,
    pub note: &'static str,
}

const fn mmc1_ram(crc32: u32, plain: usize, battery: usize, note: &'static str) -> Fix {
    Fix { crc32, mapper: None, submapper: None, timing: None, prg_ram: Some((plain, battery)), note }
}

pub const FIXES: &[Fix] = &[
    // blargg's MMC3 test ROMs for the older chip revisions. Their iNES headers say mapper 4
    // and cannot name the revision; the readmes state which chip each one targets.
    Fix {
        crc32: 0xF312_D1DE,
        mapper: None,
        submapper: Some(4),
        timing: None,
        prg_ram: None,
        note: "mmc3_irq_tests/5.MMC3_rev_A.nes: MMC3A (old IRQ behaviour)",
    },
    Fix {
        crc32: 0x633A_FE6F,
        mapper: None,
        submapper: Some(4),
        timing: None,
        prg_ram: None,
        note: "mmc3_test_2/6-MMC3_alt.nes: MMC3A (old IRQ behaviour)",
    },
    Fix {
        crc32: 0xA512_BDF6,
        mapper: None,
        submapper: Some(1),
        timing: None,
        prg_ram: None,
        note: "mmc3_test/6-MMC6.nes: MMC6",
    },
    // Family Circuit '91 (J) [!]: dumps carry an iNES header for mapper 19 (Namco 163), but
    // the board is a Namco 175 (mapper 210, submapper 1) with 2 KiB of battery-backed WRAM
    // that the game expects mirrored through $6000-$7FFF. Source: NESdev wiki "INES Mapper
    // 210" (submapper 1 game list and its Family Circuit '91 note; "Many INES Mapper 210
    // games are incorrectly set to INES Mapper 019"). As a 163, the game's WRAM-enable
    // writes to $C000 hit the 163's nametable register and put CHR-ROM in the top nametable.
    Fix {
        crc32: 0xC247_CC80,
        mapper: Some(210),
        submapper: Some(1),
        timing: None,
        prg_ram: Some((0, 0x800)),
        note: "Family Circuit '91: Namco 175 with 2 KiB battery WRAM",
    },
    // MMC1 boards with more than 8 KiB of RAM: SOROM and SZROM have a plain and a
    // battery-backed chip, SXROM 32 KiB with a battery. The games work in one bank and keep
    // their saves in another. With a single 8 KiB bank both are the same memory, so playing on
    // after saving spoils the save. Sizes: MesenNesDB.txt and FCEUX's mmc1.cpp, which agree.
    mmc1_ram(0x2225_C20F, 0x2000, 0x2000, "Genghis Khan (U): SOROM"),
    mmc1_ram(0xFB69_743A, 0x2000, 0x2000, "Aoki Ookami to Shiroki Mejika - Genghis Khan (J): SOROM"),
    mmc1_ram(0x4642_DDA6, 0x2000, 0x2000, "Nobunaga's Ambition (U): SOROM"),
    mmc1_ram(0x3F7A_D415, 0x2000, 0x2000, "Nobunaga no Yabou - Zenkokuban (J) (PRG0): SOROM"),
    mmc1_ram(0x2B11_E0B0, 0x2000, 0x2000, "Nobunaga no Yabou - Zenkokuban (J) (PRG1): SOROM"),
    mmc1_ram(0xC618_2024, 0x2000, 0x2000, "Romance of the Three Kingdoms (U): SOROM"),
    mmc1_ram(0xABBF_7217, 0x2000, 0x2000, "Sangokushi (J) (PRG0): SOROM"),
    mmc1_ram(0xCCF3_5C02, 0x2000, 0x2000, "Sangokushi (J) (PRG1): SOROM"),
    mmc1_ram(0xB874_7ABF, 0, 0x8000, "Best Play Pro Yakyuu Special (J) (PRG0): SXROM"),
    mmc1_ram(0xC3DE_7C69, 0, 0x8000, "Best Play Pro Yakyuu Special (J) (PRG1): SXROM"),
    mmc1_ram(0xC955_6B36, 0, 0x8000, "Final Fantasy I & II (J): SXROM"),
    // Only in MesenNesDB.txt. The first is the one known SZROM game (NESdev wiki "SxROM").
    mmc1_ram(0x6377_CB75, 0x2000, 0x2000, "A Ressha de Ikou (J): SZROM"),
    mmc1_ram(0xD1E5_0064, 0, 0x8000, "Dezaemon (J): 32 KiB battery RAM"),
    // Two Chinese translations sold on cartridges for PAL Famicom clones, which break on an
    // NTSC console. The NES 2.0 header database (as Mesen's UI/Dependencies/MesenNesDB.txt
    // has it) lists the first for the UA6538 PPU, "Dendy", like most games of its publisher
    // Waixing, and another dump of the second's cartridge for PAL.
    //
    // The first draws its publisher's logo for 142,000 CPU cycles with NMI off, then enables
    // NMI with its own bank still mapped. On NTSC that moment falls into vertical blanking:
    // the NMI fires at once, its handler maps another bank, and the program jams.
    Fix {
        crc32: 0x77EF_B5D9,
        mapper: None,
        submapper: None,
        timing: Some(Timing::Dendy),
        prg_ram: None,
        note: "Dragon Ball translation by Waixing: made for PAL Famicom clones",
    },
    // The second draws up to nine new characters in one NMI, with rendering on. That takes
    // 7,700 CPU cycles. Vertical blanking has 7,460 of them on PAL and 2,270 on NTSC, where
    // everything after the second character lands in random places of VRAM.
    Fix {
        crc32: 0x8599_D7A1,
        mapper: None,
        submapper: None,
        timing: Some(Timing::Pal),
        prg_ram: None,
        note: "Tenchi wo Kurau II translation (mapper 198 board): made for PAL timing",
    },
];

/// CRC32 of the cartridges with a battery in NesCartDB (snapshot of 2017-08-21), in rising
/// order. Many old dumps lack the battery flag, and without it the player's saves would be
/// gone when the emulator closes: 53 licensed Famicom games in one collection. Left out are
/// Days of Thunder and Where in Time Is Carmen Sandiego?, whose battery came only with
/// left-over boards.
const BATTERY: [u32; 305] = [
    0x0225_89B9, 0x0283_74F2, 0x03E2_898F, 0x0476_6130, 0x05F0_4EAC, 0x078C_ED30, 0x0794_F2A5, 0x0902_C8F0,
    0x093E_845F, 0x098C_672A, 0x09FF_DF45, 0x0AE3_CC5E, 0x0BBF_80CB, 0x0C17_92DA, 0x0D9F_5BD1, 0x0E16_83C5,
    0x0E99_7CF6, 0x0EC6_C023, 0x0F1B_ABE7, 0x1066_B66D, 0x10B0_F8B0, 0x10C8_F2FA, 0x1208_E754, 0x1248_326D,
    0x127D_76F4, 0x1335_CB05, 0x1352_F1B9, 0x13E0_1649, 0x1411_005B, 0x1590_CF62, 0x15FE_6D0F, 0x174F_860A,
    0x179A_0D57, 0x184C_2124, 0x18A9_F0D9, 0x18D4_4BBA, 0x1AC7_01B5, 0x1CED_086F, 0x1E47_2E7A, 0x1F6E_A423,
    0x209B_4BED, 0x20CC_079D, 0x2225_C20F, 0x23C3_FB2D, 0x23E9_C736, 0x250F_7913, 0x252F_FD12, 0x2545_214C,
    0x2595_2141, 0x2604_9798, 0x2651_F227, 0x26CE_C726, 0x2856_111F, 0x2858_933B, 0x286F_CD20, 0x2A19_19FE,
    0x2B14_97DC, 0x2BB3_DABE, 0x2BFB_1186, 0x2C08_8DC5, 0x2C33_161D, 0x2D02_0965, 0x3057_B904, 0x31C7_AD13,
    0x332C_47E0, 0x34DE_BDFD, 0x3691_C120, 0x369D_A42D, 0x3708_8EFF, 0x37B6_2D04, 0x3836_EEAC, 0x391A_A1B8,
    0x39D4_3261, 0x39F2_CE4B, 0x3B3F_88F0, 0x3BBF_F3A6, 0x3D09_96B2, 0x3D4B_64F1, 0x3F15_D20D, 0x3F2B_DA65,
    0x3F7A_D415, 0x3FE2_72FB, 0x3FF4_4F87, 0x40D1_59B6, 0x43D0_1C10, 0x44B0_60DA, 0x4582_F22E, 0x459D_0C2A,
    0x45F0_3D2E, 0x4640_EBE0, 0x4642_DDA6, 0x466E_FDC2, 0x46F3_0F2D, 0x47B6_A39F, 0x47C2_020B, 0x47FD_88CF,
    0x4823_EEFE, 0x48CA_0EE1, 0x4981_87B6, 0x4C0E_8BBB, 0x4D1D_F589, 0x506E_259D, 0x532A_27E6, 0x5337_F73C,
    0x5539_7DB3, 0x565A_4681, 0x57E2_20D0, 0x57E9_B21C, 0x5850_7BC9, 0x58A7_4747, 0x5944_9E3B, 0x5A04_54F3,
    0x5A5A_0CD9, 0x5A8B_4DA8, 0x5BC9_D7A1, 0x5C12_3EF7, 0x5D10_5C10, 0x5DE6_1639, 0x5ED6_F221, 0x60EA_98A0,
    0x61A8_52EA, 0x6346_9396, 0x6396_B988, 0x668D_1715, 0x6755_5417, 0x6A1F_628A, 0x6BC3_3D2F, 0x6C94_0A59,
    0x6F4E_4312, 0x708E_A2BE, 0x70F6_7AB7, 0x71D8_C6E9, 0x73F7_E5D8, 0x7433_87FF, 0x771C_E357, 0x7AE0_BF3C,
    0x7EE0_2CA2, 0x83CB_743F, 0x83EA_F3B1, 0x8500_90BC, 0x85BC_0777, 0x85F1_2D37, 0x8695_01CA, 0x8891_29CB,
    0x8950_37BC, 0x89E0_85FE, 0x8BCB_0993, 0x8C4D_59D6, 0x8C5A_784E, 0x8CA7_2D80, 0x8CE4_78DB, 0x8D26_FDEA,
    0x8DCD_9486, 0x8EE2_5F78, 0x8EEF_8B76, 0x8F01_1713, 0x9129_89DC, 0x91E2_E863, 0x923F_915B, 0x9254_7F1C,
    0x9273_F18E, 0x93A2_EEFB, 0x9509_F703, 0x956E_3D90, 0x9677_3F32, 0x972D_08C5, 0x974E_8840, 0x97CA_D370,
    0x97D5_2C06, 0x98CC_C9AB, 0x9984_22FC, 0x9B20_8AB1, 0x9B3C_5124, 0x9B54_7E05, 0x9B82_1A83, 0x9BAC_73EF,
    0x9BDC_D892, 0x9C18_762B, 0x9CBA_DC25, 0x9CFA_55E7, 0x9D45_D8EC, 0x9D97_6153, 0x9D9A_4A26, 0x9E35_6267,
    0x9EBD_C94E, 0x9F01_687D, 0x9F27_12DF, 0xA25A_750F, 0xA262_3BC1, 0xA2F7_13C0, 0xA406_2017, 0xA49B_48B8,
    0xA4BD_CC1D, 0xA4DC_DF28, 0xA4E9_35DF, 0xA558_FB52, 0xA60F_BA51, 0xA86A_5318, 0xA980_46B8, 0xABAA_6F78,
    0xABBF_7217, 0xACA1_5643, 0xACE5_6F39, 0xAE5C_3D94, 0xB175_74F3, 0xB253_0AFC, 0xB2EF_7F4B, 0xB305_99A1,
    0xB5F7_E661, 0xB5FF_71AB, 0xB640_78F3, 0xB7D6_9A6D, 0xBA32_2865, 0xBA43_568A, 0xBA76_6EC6, 0xBAEB_A201,
    0xBB43_5255, 0xBC11_E61A, 0xBC80_FB52, 0xBDC1_24E5, 0xBE25_0388, 0xBE3B_F3B3, 0xC22B_C87B, 0xC247_CC80,
    0xC2EF_3422, 0xC30C_9EC9, 0xC3DE_7C69, 0xC483_63B4, 0xC4E1_886F, 0xC618_2024, 0xC622_4026, 0xC918_7B43,
    0xC948_4BB3, 0xC955_6B36, 0xC9ED_F585, 0xCA50_3F32, 0xCA73_0971, 0xCB0A_76B1, 0xCB32_E243, 0xCB5A_CB49,
    0xCCF3_5C02, 0xCD7A_2FD7, 0xCEA3_5D5A, 0xCEBD_2A31, 0xCEE5_857B, 0xCF23_290F, 0xCF40_B1C5, 0xCFD4_A281,
    0xD054_FFB0, 0xD0A9_F4E1, 0xD0CC_5EC8, 0xD0E5_3454, 0xD29D_B3C7, 0xD44B_412E, 0xD532_E98F, 0xD68A_6F33,
    0xD721_5873, 0xD779_4AFC, 0xD9BB_572C, 0xDA8E_4AF4, 0xDB2D_4F9D, 0xDB56_4628, 0xDC1E_07D2, 0xDC45_A886,
    0xDE9C_9C64, 0xDFC0_CE21, 0xE08C_8A60, 0xE138_3DEB, 0xE149_E0B2, 0xE192_93A2, 0xE244_83B1, 0xE46A_EE21,
    0xE4A7_D436, 0xE616_FF0A, 0xE63D_9193, 0xE64B_8975, 0xE8BA_A782, 0xE94D_5181, 0xEAF7_ED72, 0xEB92_B32A,
    0xEBCF_8419, 0xECBF_33CE, 0xED7F_5555, 0xEE8E_6553, 0xEEE6_314E, 0xEEE9_A682, 0xF005_84B6, 0xF011_E490,
    0xF053_AC5F, 0xF19A_11AF, 0xF4B7_0BFE, 0xF540_677B, 0xF5B2_AFCA, 0xF6B9_799C, 0xF714_FAE3, 0xF71E_7EDD,
    0xF760_6810, 0xF79A_75D7, 0xF7E0_7B83, 0xF885_D931, 0xFA2A_8A8B, 0xFB1C_0551, 0xFB69_743A, 0xFE34_88D1,
    0xFE36_4BE5,
];

/// Further games with a battery whose usual dump does not say so. Source: the battery column of
/// the NES 2.0 header database, as Mesen's UI/Dependencies/MesenNesDB.txt has it. (Bandai's
/// EEPROMs need no battery and no entry.)
const MORE_BATTERIES: [u32; 10] = [
    0x0973_F714, // Jangou (J)
    0x2470_402B, // Famicom Igo Nyuumon (J)
    0x2DD7_1ACB, // Dragon Quest IV (J) (PRG0)
    0x7172_F3D4, // Kabushiki Doujou (J)
    0x07D9_2C31, // RPG Jinsei Game (J)
    0x20D5_BA91, // Guangming zhi Shen (Shining Force)
    0x3EFF_62E4, // Dark Lord (J)
    0x8260_5520, // Zhengjiu Shiji
    0xA58A_8DA1, // Ushio to Tora (J)
    0xBF7F_54B4, // Baseball Fighter (J)
];

/// CRC32 of the cartridges with a battery and the first revision of the MMC1, the MMC1A, in
/// NesCartDB, in rising order. That one cannot switch the RAM off, which iNES 1.0 has no way
/// to say. The Money Game needs the difference: it writes the bit and goes on using the RAM.
/// https://www.nesdev.org/wiki/INES_Mapper_155
const MMC1A: [u32; 45] = [
    0x0902_C8F0, 0x1208_E754, 0x1AC7_01B5, 0x26CE_C726, 0x2858_933B, 0x2BFB_1186, 0x3057_B904, 0x3836_EEAC,
    0x3BBF_F3A6, 0x3F7A_D415, 0x3FE2_72FB, 0x44B0_60DA, 0x4642_DDA6, 0x466E_FDC2, 0x46F3_0F2D, 0x47FD_88CF,
    0x4981_87B6, 0x4C0E_8BBB, 0x5A5A_0CD9, 0x73F7_E5D8, 0x89E0_85FE, 0x8DCD_9486, 0x9254_7F1C, 0x9273_F18E,
    0x97D5_2C06, 0x9CFA_55E7, 0x9EBD_C94E, 0xA49B_48B8, 0xABAA_6F78, 0xABBF_7217, 0xAE5C_3D94, 0xB5F7_E661,
    0xBA32_2865, 0xC30C_9EC9, 0xC948_4BB3, 0xCD7A_2FD7, 0xCFD4_A281, 0xD29D_B3C7, 0xD44B_412E, 0xDC1E_07D2,
    0xDFC0_CE21, 0xE192_93A2, 0xEAF7_ED72, 0xED7F_5555, 0xFB69_743A,
];

/// Whether an MMC1 board is known to have the MMC1A (mapper 155 where the header knows).
pub(crate) fn is_mmc1a(info: &RomInfo) -> bool {
    info.mapper == 155 || (!info.nes2 && MMC1A.binary_search(&info.crc32).is_ok())
}

/// TwinBee (J), whose header says mapper 3 (CNROM). NesCartDB: board KONAMI-74*139/74, which
/// got mapper number 87 after iNES. Its CHR latch is at $6000, where CNROM has nothing, so
/// the enemies of stages 4 and 5 were drawn from the wrong half of the CHR ROM. `create`
/// picks the board; the number stays, because quick saves carry it.
pub(crate) fn is_j87(info: &RomInfo) -> bool {
    info.mapper == 87 || (info.mapper == 3 && !info.nes2 && info.crc32 == 0x985B_1D05)
}

/// iNES 1.0 images made for the Arkanoid paddle of the Famicom, which is wired differently
/// from the one sold with the NES version. Their headers cannot name a controller. Each
/// reads the button from $4016 bit 1 and the knob from $4017 bit 1.
const FAMICOM_PADDLE: [u32; 3] = [
    0xD89E_5A67, // Arkanoid (J)
    0x0F14_1525, // Arkanoid II (J)
    0x99D3_8676, // Taito Chase H.Q. (J)
];

/// Whether the game in `image`, parsed as `info`, expects the Famicom's version of the
/// Arkanoid paddle. A NES 2.0 header says so in byte 15.
pub fn famicom_paddle(image: &[u8], info: &RomInfo) -> bool {
    if info.nes2 {
        matches!(image.get(15).map(|device| device & 0x7F), Some(0x10 | 0x11))
    } else {
        FAMICOM_PADDLE.contains(&info.crc32)
    }
}

/// Boards with solder pads for the mirroring that were dumped with the wrong header bit, as
/// NesCartDB has the pads. Only images where the difference shows in the first 40 seconds:
/// attributes of two screens in one, or the next screen while it is being drawn.
const MIRRORING: [(u32, Mirroring); 14] = [
    (0x8BAA_5FF2, Mirroring::Vertical),   // Yie Ar Kung-Fu (J) (V1.2)
    (0x12E6_CB79, Mirroring::Horizontal), // Door Door (J)
    (0x9085_05EE, Mirroring::Horizontal), // Super Arabian (J)
    (0x1DBD_1D2B, Mirroring::Vertical),   // Geimos (J)
    (0x02D7_976B, Mirroring::Horizontal), // Penguin-kun Wars (J)
    (0x8575_A0CB, Mirroring::Vertical),   // Hydlide Special (J)
    (0x684A_FCCD, Mirroring::Vertical),   // Space Hunter (J)
    (0x87D7_CAF0, Mirroring::Horizontal), // Family Computer Othello (J) (PRG0)
    (0xB04B_A659, Mirroring::Vertical),   // The Black Bass (J)
    (0x370C_EB65, Mirroring::Vertical),   // Family Trainer 5: Meiro Daisakusen (J)
    (0x6CCA_1C1F, Mirroring::Vertical),   // Family Trainer 7 (J)
    (0x8A12_A7D9, Mirroring::Vertical),   // Family Trainer 8: Totsugeki! Fuuun Takeshi-jou (J)
    (0xDD8E_D0F7, Mirroring::Vertical),   // Kamen Rider Club (J)
    (0x2061_772A, Mirroring::Vertical),   // Jinguuji Saburou: Toki no Sugiyuku Mama ni (J)
];

/// Games that do not start when all of the console's RAM is zero, as it is here at power-on
/// but on no real console. Minna no Taabou no Nakayoshi Daisakusen (J) (PRG0): the first
/// NMI comes before the program has cleared its RAM, and draws the list it finds at $11
/// until an $FF ends it. Zeros never do. PRG1 corrected that.
const NEEDS_RAM_PATTERN: [u32; 1] = [0x5550_42B3];

/// Whether the game needs the RAM contents of a real console, see `Nes::fill_ram_like_a_famicom`.
pub fn needs_ram_pattern(info: &RomInfo) -> bool {
    !info.nes2 && NEEDS_RAM_PATTERN.contains(&info.crc32)
}

/// Apply a correction to an iNES (not NES 2.0) image if one is known. `crc32` is the
/// checksum of the data in the file, which `info.crc32` is not if the header claims more.
pub fn apply(info: &mut RomInfo, crc32: u32) {
    if info.nes2 {
        return;
    }
    let had_battery = info.battery;
    if !info.battery && (BATTERY.binary_search(&crc32).is_ok() || MORE_BATTERIES.contains(&crc32)) {
        // The same RAM as before, so quick saves still fit.
        info.battery = true;
        info.prg_nvram_size = std::mem::take(&mut info.prg_ram_size);
    }
    if let Some(&(_, pads)) = MIRRORING.iter().find(|&&(known, _)| known == crc32) {
        if info.mirroring != pads {
            info.mirroring = pads;
            info.warnings.push(format!("wrong mirroring in header; the board has it {pads:?}"));
        }
    }
    if let Some(fix) = FIXES.iter().find(|f| f.crc32 == crc32) {
        info.mapper = fix.mapper.unwrap_or(info.mapper);
        info.submapper = fix.submapper.unwrap_or(info.submapper);
        info.timing = fix.timing.unwrap_or(info.timing);
        if let Some((plain, battery)) = fix.prg_ram {
            info.battery = true;
            info.prg_ram_size = plain;
            info.prg_nvram_size = battery;
        }
        info.warnings.push(format!("header corrected from database: {}", fix.note));
    }
    if info.battery && !had_battery {
        info.warnings.push(crate::rom::BATTERY_NOT_IN_HEADER.into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rom::parse;

    /// An iNES image that passes for the one with checksum `crc32`.
    fn known(flags6: u8, flags7: u8, prg: u8, chr: u8, crc32: u32) -> RomInfo {
        let mut image = vec![b'N', b'E', b'S', 0x1A, prg, chr, flags6, flags7, 0, 0, 0, 0, 0, 0, 0, 0];
        for page in 0..usize::from(prg) * 16 + usize::from(chr) * 8 {
            image.extend_from_slice(&[page as u8; 0x400]);
        }
        let mut info = parse(&image).unwrap();
        info.crc32 = crc32;
        apply(&mut info, crc32);
        info
    }

    #[test]
    fn known_battery_boards_save_even_if_the_header_forgot() {
        assert!(BATTERY.is_sorted());
        // MMC1, MMC4, X1-005 (128 bytes inside the chip), Namco 163 (chip RAM) and MMC3.
        for (flags6, flags7, crc32, size) in [
            (0x10, 0x00, 0x46F3_0F2D, 0x2000),
            (0xA0, 0x00, 0x9B54_7E05, 0x2000),
            (0x01, 0x50, 0x0E16_83C5, 0x80),
            (0x31, 0x10, 0x0C17_92DA, 0x2080),
            (0x40, 0x00, 0xDC45_A886, 0x2000),
        ] {
            let forgot = known(flags6, flags7, 8, 16, crc32);
            assert!(forgot.battery, "{crc32:08X}");
            let mut cart = crate::create_mapper(&forgot).unwrap();
            assert_eq!(cart.battery_ram().map(<[u8]>::len), Some(size), "{crc32:08X}");
            assert_eq!(cart.load_battery_ram(&vec![0x5A; size]), crate::BatteryFit::Exact);
            assert!(cart.battery_ram().unwrap().iter().all(|&byte| byte == 0x5A));

            // The same board as with the flag, and quick saves made without it still load.
            let mut said = known(flags6 | 2, flags7, 8, 16, 0);
            said.crc32 = crc32;
            let said = crate::create_mapper(&said).unwrap();
            assert_eq!(said.battery_ram().map(<[u8]>::len), Some(size));
            let old = crate::create_mapper(&known(flags6, flags7, 8, 16, 0)).unwrap();
            assert_eq!(old.battery_ram(), None);
            cart.load_state(&old.save_state()).unwrap();
            assert_eq!(cart.battery_ram().map(<[u8]>::len), Some(size));
        }
        // NES 2.0 headers are taken at their word.
        assert!(!known(0x10, 0x08, 8, 16, 0x46F3_0F2D).battery);
    }

    #[test]
    fn the_first_mmc1_cannot_switch_its_ram_off() {
        assert!(MMC1A.is_sorted());
        // (flags 6, flags 7, checksum, RAM still there after the switch)
        for (flags6, flags7, crc32, stays) in [
            (0x12, 0x00, 0xCFD4_A281, true),  // The Money Game with a complete header
            (0x10, 0x00, 0xCFD4_A281, true),  // and as it is found
            (0xB2, 0x90, 0, true),            // mapper 155
            (0x12, 0x00, 0, false),
        ] {
            let mut cart = crate::create_mapper(&known(flags6, flags7, 8, 4, crc32)).unwrap();
            assert_eq!(cart.battery_ram().map(<[u8]>::len), Some(0x2000));
            cart.cpu_write(0x6000, 0x5A);
            for bit in [0, 0, 0, 0, 1] {
                cart.cpu_clock();
                cart.cpu_clock();
                cart.cpu_write(0xE000, bit);
            }
            assert_eq!(cart.cpu_read(0x6000, 0) == 0x5A, stays, "{flags6:X} {crc32:X}");
        }
    }

    #[test]
    fn solder_pads_come_from_the_board_except_in_older_quick_saves() {
        let pages = |cart: &dyn crate::Mapper| (cart.base().mirroring, cart.base().nt_map);
        for &(crc32, pads) in &MIRRORING {
            // CNROM; the wrong bit, then the right one.
            for wrong in [true, false] {
                let vertical = (pads == Mirroring::Vertical) != wrong;
                let image = |crc32| known(0x30 | u8::from(vertical), 0, 2, 2, crc32);
                let mut cart = crate::create_mapper(&image(crc32)).unwrap();
                assert_eq!(cart.base().mirroring, pads);
                // An older quick save goes on as it was: its nametables are filled that way.
                let old = crate::create_mapper(&image(0)).unwrap();
                assert_eq!(pages(&*old) == pages(&*cart), !wrong);
                cart.load_state(&old.save_state()).unwrap();
                assert_eq!(pages(&*cart), pages(&*old));
            }
        }
    }

    #[test]
    fn translations_for_famicom_clones_get_their_console() {
        assert_eq!(known(0x40, 0, 16, 0, 0x77EF_B5D9).timing, Timing::Dendy);
        assert_eq!(known(0x43, 0, 40, 0, 0x8599_D7A1).timing, Timing::Pal);
        assert_eq!(known(0x40, 0, 16, 0, 0).timing, Timing::Ntsc);
        assert_eq!(known(0x40, 8, 16, 0, 0x77EF_B5D9).timing, Timing::Ntsc);
    }

    #[test]
    fn twinbee_switches_chr_at_6000_under_its_old_mapper_number() {
        let bank = |crc32| {
            let info = known(0x30, 0, 2, 2, crc32);
            assert_eq!(info.mapper, 3);
            let mut cart = crate::create_mapper(&info).unwrap();
            let first = cart.ppu_peek(0);
            cart.cpu_write(0x6000, 2); // D1 drives the lower bank line
            (cart.ppu_peek(0) - first, cart.save_state())
        };
        let (cnrom, old) = bank(0);
        let (j87, _) = bank(0x985B_1D05);
        assert_eq!((cnrom, j87), (0, 8));
        let mut cart = crate::create_mapper(&known(0x30, 0, 2, 2, 0x985B_1D05)).unwrap();
        cart.load_state(&old).unwrap();
        cart.cpu_write(0x6000, 2);
        assert_eq!(cart.ppu_peek(0x1C00), cart.ppu_peek(0) + 7);
        assert_eq!(cart.base().chr_map[0], 0x2000);
    }

    #[test]
    fn famicom_paddle_follows_the_game() {
        let info = |flags7, crc32| known(0x30, flags7, 2, 2, crc32);
        assert!(famicom_paddle(&[0; 16], &info(0, 0xD89E_5A67)));
        assert!(!famicom_paddle(&[0; 16], &info(0, 0x32FB_0583))); // Arkanoid (U)
        let mut header = [0; 16];
        for (device, famicom) in [(0x0F, false), (0x10, true), (0x11, true), (0x90, true)] {
            header[15] = device;
            assert_eq!(famicom_paddle(&header, &info(8, 0)), famicom);
            assert!(!famicom_paddle(&header, &info(0, 0)));
        }
    }
}
