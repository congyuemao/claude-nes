//! The Vs. UniSystem, Nintendo's arcade cabinet around a NES: which PPU a
//! game was sold with, which protection chip it asks and which stick is the
//! first player's. A NES 2.0 header says all of it. An iNES 1.0 header says
//! at most that it is a Vs. game, so known dumps are looked up by CRC.
//! References: NESdev wiki, "Vs. System" and "NES 2.0".

use crate::rom::{ConsoleType, Mirroring, RomInfo};

/// The PPUs of the cabinets. All put out RGB instead of composite video.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VsPpu {
    /// RP2C03 and RC2C03: colours close to a NES.
    Rp2c03,
    /// RP2C04-0001 to -0004: the same colours in another order each.
    Rp2c04(u8),
    /// RC2C05-01 to -04: the RP2C03's colours, `$2000` and `$2001` swapped,
    /// and all but -01 are known to identify themselves in `$2002`.
    Rc2c05(u8),
}

/// What third parties added against copying.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VsProtection {
    None,
    RbiBaseball,
    TkoBoxing,
    SuperXevious,
    /// Vs. Ice Climber wants to see buttons 3 and 4 held all the time.
    IceClimber,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VsSystem {
    pub ppu: VsPpu,
    pub protection: VsProtection,
    /// The first player has the left stick, which is read at `$4017`.
    pub first_player_left: bool,
    /// Made for the Vs. DualSystem: two consoles sharing a program.
    pub dual: bool,
}

impl VsSystem {
    /// A cabinet nothing is known about.
    pub const PLAIN: VsSystem =
        VsSystem { ppu: VsPpu::Rp2c03, protection: VsProtection::None, first_player_left: false, dual: false };

    /// From bytes 13 (Vs. System Type) and 15 (Default Expansion Device) of
    /// a NES 2.0 header.
    pub(crate) fn from_header(system_type: u8, device: u8) -> VsSystem {
        let ppu = match system_type & 0x0F {
            kind @ 2..=5 => VsPpu::Rp2c04(kind - 1),
            kind @ 8..=11 => VsPpu::Rc2c05(kind - 7),
            _ => VsPpu::Rp2c03,
        };
        let protection = match system_type >> 4 {
            1 => VsProtection::RbiBaseball,
            2 => VsProtection::TkoBoxing,
            3 => VsProtection::SuperXevious,
            4 => VsProtection::IceClimber,
            _ => VsProtection::None,
        };
        VsSystem { ppu, protection, first_player_left: device == 5, dual: matches!(system_type >> 4, 5 | 6) }
    }
}

const C03: VsPpu = VsPpu::Rp2c03;
const C04_1: VsPpu = VsPpu::Rp2c04(1);
const C04_2: VsPpu = VsPpu::Rp2c04(2);
const C04_3: VsPpu = VsPpu::Rp2c04(3);
const C04_4: VsPpu = VsPpu::Rp2c04(4);
const LEFT: bool = true;
const RIGHT: bool = false;

/// Dumps by the CRC32 of PRG ROM followed by CHR ROM: mapper, PPU,
/// protection, and the first player's stick.
///
/// Source: MAME's `vsnes.cpp` (the comments there name the boards, palettes,
/// protections and control panels), with the CRCs of the single chips combined
/// into one. The combined CRCs of Star Luster, T.K.O. Boxing and Ninja
/// Jajamaru Kun match dumps of these games. Where a game offers its PPU
/// on DIP switches, this is the one for all switches off.
type Dump = (u32, u16, VsPpu, VsProtection, bool);
#[rustfmt::skip]
const DUMPS: &[Dump] = {
    use VsPpu::Rc2c05;
    use VsProtection::*;
    &[
        (0x0135_7944, 99, C04_1, None, LEFT), // Battle City
        (0x159E_F3C1, 99, C03, None, LEFT), // Star Luster
        (0xFFBE_F374, 2, C04_2, None, LEFT), // Castlevania
        (0x0FA3_22C2, 99, C04_4, None, LEFT), // Clu Clu Land
        (0x2B85_420E, 1, C04_3, None, LEFT), // Dr. Mario
        (0xF06F_C822, 99, C04_3, None, LEFT), // Excitebike (set EB4-3 E)
        (0xC953_21A8, 99, C04_3, None, LEFT), // Excitebike (set EB4-3 ?)
        (0xFB0D_DDE7, 99, C04_4, None, LEFT), // Excitebike (set EB4-4 A)
        (0x74F7_13B4, 75, C04_3, None, LEFT), // The Goonies (set E)
        (0x1CA4_5A6D, 99, C04_4, IceClimber, LEFT), // Ice Climber (set IC4-4 B-1)
        (0xEF7A_F338, 99, C04_4, None, LEFT), // Ice Climber (set IC4-4 ?)
        (0xE8B2_0197, 99, C04_2, None, LEFT), // Mach Rider (Endurance Course Version)
        (0xABE8_E174, 99, C04_1, None, LEFT), // Mach Rider (Fighting Course Version, set MR4-1 A)
        (0xE454_85A5, 206, C04_1, RbiBaseball, LEFT), // Atari R.B.I. Baseball (set 1)
        (0x8337_E123, 206, C04_1, RbiBaseball, LEFT), // Atari R.B.I. Baseball (set 2)
        (0x98E3_C75A, 99, C04_4, None, RIGHT), // Super Mario Bros. (set SM4-4 E)
        (0x7CFF_0F84, 99, C04_4, None, RIGHT), // Super Mario Bros. (set ?, harder)
        (0x40EF_00FE, 99, C04_4, None, RIGHT), // Skate Kids (hack of Super Mario Bros.)
        (0x21A6_53C7, 206, C04_1, None, LEFT), // Super SkyKid
        (0x52C5_01D0, 206, C04_3, TkoBoxing, RIGHT), // T.K.O. Boxing
        (0x4836_1E79, 99, C04_2, None, LEFT), // Stroke & Match Golf (Men Version, set GF4-2 F)
        (0xB1C4_C508, 99, C04_2, None, LEFT), // Stroke & Match Golf (Men Version, set GF4-2 ?)
        (0x9768_E5E0, 99, C03, None, LEFT), // Stroke & Match Golf (Men Version) (Japan, set GF3 B)
        (0x889A_02A9, 99, C04_2, None, LEFT), // Stroke & Match Golf (Ladies Version, set LG4 E)
        (0x63AB_F889, 99, C04_2, None, LEFT), // Stroke & Match Golf (Ladies Version, set LG4 ?)
        (0xCA3E_9B1A, 99, C04_1, None, LEFT), // Pinball (US, set PN4 E-1)
        (0x6647_1EFE, 99, C03, None, LEFT), // Pinball (Japan, set PN3 B)
        (0x9AE2_BAA0, 99, C04_2, None, LEFT), // Slalom
        (0xE265_93E1, 99, C04_2, None, LEFT), // Soccer (set SC4-2 A)
        (0x766C_2CAC, 99, C04_3, None, LEFT), // Soccer (set SC4-3 ?)
        (0xEE8A_F512, 75, C04_1, None, LEFT), // Gradius (US, set GR E)
        (0x2019_FE65, 67, C04_1, None, LEFT), // Platoon
        (0x535E_6152, 99, Rc2c05(2), None, RIGHT), // Mighty Bomb Jack (Japan)
        (0xC20E_9CA7, 99, Rc2c05(1), None, LEFT), // Ninja Jajamaru Kun (Japan)
        (0x8C0C_2DF5, 2, Rc2c05(4), None, LEFT), // Top Gun
        (0x1201_2CD9, 206, C04_1, SuperXevious, LEFT), // Super Xevious
        (0xABE1_A0C2, 99, C03, None, RIGHT), // Duck Hunt (set DH3 E)
        (0xC318_45AB, 99, C04_1, None, RIGHT), // Hogan's Alley (set HA4-1 E-1)
        (0x832C_F592, 206, C04_1, None, RIGHT), // Freedom Force
    ]
};

/// Two programs of 24 or 32 KiB in one iNES 1.0 image, one for each console
/// of a DualSystem. Gumshoe also has 48 KiB: 40 KiB for one console, and
/// nothing at the end, where the second program's reset vector would be.
fn holds_two_programs(info: &RomInfo) -> bool {
    let reset_vector = |end: usize| u16::from_le_bytes([info.prg_rom[end - 4], info.prg_rom[end - 3]]);
    let starts = |end: usize| (0x8000..0xFFFF).contains(&reset_vector(end));
    match info.prg_rom.len() {
        0xC000 => starts(0x6000) && starts(0xC000),
        0x10000 => starts(0x8000) && starts(0x10000),
        _ => false,
    }
}

/// Complete the description of a Vs. game.
pub(crate) fn identify(info: &mut RomInfo) {
    let known = DUMPS.iter().find(|dump| !info.nes2 && dump.0 == info.crc32);
    let mut vs = match info.console_type {
        ConsoleType::VsSystem(vs) => vs,
        // Mapper 99 is the cabinet's main board without a daughterboard, and
        // 151 was a mistaken second number for a VRC1 (75) on one.
        _ if matches!(info.mapper, 99 | 151) || known.is_some() => VsSystem::PLAIN,
        _ => return,
    };
    if info.mapper == 151 {
        info.mapper = 75;
    }
    if let Some(&(_, mapper, ppu, protection, first_player_left)) = known {
        vs = VsSystem { ppu, protection, first_player_left, dual: false };
        // Otherwise the board in the header does as well (an NROM for a game
        // that never switches CHR, an MMC3 for a Namco 108).
        if protection != VsProtection::None || (mapper == 99 && info.chr_rom.len() > 0x2000) {
            info.mapper = mapper;
        }
        info.warnings.push("Vs. System game: PPU, controls and protection from a table".into());
    } else if info.mapper == 99 && !info.nes2 {
        vs.dual = holds_two_programs(info);
    }
    // The cabinet has 4 KiB of its own for the nametables, whatever the board
    // would do with them in a console.
    info.mirroring = Mirroring::FourScreen;
    info.console_type = ConsoleType::VsSystem(vs);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rom::{parse, Crc32};

    /// An iNES 1.0 image, or a NES 2.0 one with these bytes 13 and 15.
    fn image(mapper: u8, prg_16k: u8, chr_8k: u8, nes2: Option<(u8, u8)>) -> Vec<u8> {
        let mut data = vec![0; 16 + usize::from(prg_16k) * 0x4000 + usize::from(chr_8k) * 0x2000];
        data[..8].copy_from_slice(&[b'N', b'E', b'S', 0x1A, prg_16k, chr_8k, mapper << 4, mapper & 0xF0]);
        if let Some((system_type, device)) = nes2 {
            data[7] |= 8 | 1;
            data[13] = system_type;
            data[15] = device;
        }
        data
    }

    fn vs(data: &[u8]) -> VsSystem {
        match parse(data).unwrap().console_type {
            ConsoleType::VsSystem(vs) => vs,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_nes2_header_describes_the_cabinet() {
        let ppu = |low| vs(&image(1, 2, 1, Some((low, 4)))).ppu;
        assert_eq!(ppu(0), VsPpu::Rp2c03);
        assert_eq!([2, 3, 4, 5].map(ppu), [1, 2, 3, 4].map(VsPpu::Rp2c04));
        assert_eq!([8, 9, 10, 11].map(ppu), [1, 2, 3, 4].map(VsPpu::Rc2c05));
        let hardware = |high: u8| vs(&image(1, 2, 1, Some((high << 4, 4))));
        use VsProtection::*;
        assert_eq!([0, 1, 2, 3, 4].map(|h| hardware(h).protection), [None, RbiBaseball, TkoBoxing, SuperXevious, IceClimber]);
        assert_eq!([0, 4, 5, 6].map(|h| hardware(h).dual), [false, false, true, true]);
        assert_eq!([0, 4, 5].map(|device| vs(&image(1, 2, 1, Some((0, device)))).first_player_left), [false, false, true]);
    }

    #[test]
    fn mappers_99_and_151_are_vs_games_without_being_marked() {
        for (mapper, becomes) in [(99, 99), (151, 75)] {
            let info = parse(&image(mapper, 2, 2, Option::None)).unwrap();
            assert_eq!((info.mapper, info.mirroring), (becomes, Mirroring::FourScreen));
            assert_eq!(info.console_type, ConsoleType::VsSystem(VsSystem::PLAIN));
        }
        assert_eq!(parse(&image(75, 2, 2, Option::None)).unwrap().console_type, ConsoleType::Nes);
        // Marked in an iNES 1.0 header: the board stays.
        let mut marked = image(2, 8, 0, Option::None);
        marked[7] |= 1;
        let info = parse(&marked).unwrap();
        assert_eq!((info.mapper, info.mirroring), (2, Mirroring::FourScreen));
        assert_eq!(info.console_type, ConsoleType::VsSystem(VsSystem::PLAIN));
    }

    /// Four numbers written to the four nametables stay apart, also on boards
    /// that switch the mirroring in a console.
    #[test]
    fn every_board_has_four_nametables_in_a_cabinet() {
        let write = |cart: &mut dyn crate::Mapper, address: u16, value: u8| {
            cart.cpu_clock();
            cart.cpu_clock();
            cart.cpu_write(address, value);
        };
        for mapper in [0, 1, 2, 4, 67, 75, 99, 206] {
            for nes2 in [Option::None, Some((0, 4))] {
                let mut data = image(mapper, 8, 4, nes2);
                data[7] |= 1;
                let info = parse(&data).unwrap();
                let mut cart = crate::create_mapper(&info).unwrap();
                for address in [0x8000, 0x9000, 0xA000, 0xE800, 0x9000] {
                    write(&mut *cart, address, 1);
                }
                for i in 0..4u16 {
                    cart.ppu_write(0x2000 + i * 0x400, 1 + i as u8);
                }
                let seen = [0, 1, 2, 3].map(|i| cart.ppu_peek(0x2000 + i * 0x400));
                assert_eq!(seen, [1, 2, 3, 4], "{mapper} {nes2:?}");
            }
        }
    }

    /// v0.4.0 ran marked games as if they were for a console.
    #[test]
    fn a_state_with_two_nametables_shows_what_it_showed() {
        for (flags6, pages) in [(0u8, [1, 1, 2, 2]), (1, [1, 2, 1, 2])] {
            let mut data = image(2, 8, 0, Option::None);
            data[6] |= flags6;
            let mut old = crate::create_mapper(&parse(&data).unwrap()).unwrap();
            for (i, page) in pages.into_iter().enumerate() {
                old.ppu_write(0x2000 + i as u16 * 0x400, page);
            }
            data[7] |= 1;
            let mut cart = crate::create_mapper(&parse(&data).unwrap()).unwrap();
            cart.load_state(&old.save_state()).unwrap();
            let seen = |cart: &dyn crate::Mapper| [0, 1, 2, 3].map(|i| cart.ppu_peek(0x2000 + i * 0x400));
            assert_eq!(seen(&*cart), pages);
            cart.ppu_write(0x2C00, 9);
            assert_eq!(seen(&*cart)[..3], pages[..3]);
            // Its own states come back as they are, and only a cabinet takes the old ones so.
            let state = cart.save_state();
            cart.load_state(&state).unwrap();
            assert_eq!(cart.save_state(), state);
            assert!(old.load_state(&state).is_err());
        }
    }

    /// Give the last bytes of `data` the value that makes its CRC32 `target`.
    fn force_crc(data: &mut [u8], target: u32) {
        let crc = |bytes: &[u8]| {
            let mut crc = Crc32::new();
            crc.update(bytes);
            crc.finish()
        };
        let end = data.len();
        data[end - 4..].fill(0);
        // Each bit of the last four bytes flips a fixed set of CRC bits.
        let zero = crc(data);
        let mut rows: Vec<(u32, u32)> = (0..32)
            .map(|bit| {
                data[end - 4 + bit / 8] ^= 1 << (bit % 8);
                let effect = crc(data) ^ zero;
                data[end - 4 + bit / 8] ^= 1 << (bit % 8);
                (effect, 1 << bit)
            })
            .collect();
        let (mut wanted, mut patch) = (zero ^ target, 0u32);
        for column in 0..32 {
            let pivot = rows.iter().position(|row| row.0 >> column & 1 != 0).unwrap();
            let pivot = rows.swap_remove(pivot);
            for row in &mut rows {
                if row.0 >> column & 1 != 0 {
                    *row = (row.0 ^ pivot.0, row.1 ^ pivot.1);
                }
            }
            if wanted >> column & 1 != 0 {
                wanted ^= pivot.0;
                patch ^= pivot.1;
            }
        }
        data[end - 4..].copy_from_slice(&patch.to_le_bytes());
        assert_eq!(crc(data), target);
    }

    #[test]
    fn known_dumps_get_what_ines1_cannot_say() {
        let known = |mapper, prg, chr, crc| {
            let mut data = image(mapper, prg, chr, Option::None);
            force_crc(&mut data[16..], crc);
            parse(&data).unwrap()
        };
        // T.K.O. Boxing, whose dump names the VRC1.
        let info = known(151, 4, 8, 0x52C5_01D0);
        assert_eq!((info.mapper, info.mirroring), (206, Mirroring::FourScreen));
        let ConsoleType::VsSystem(vs) = info.console_type else { panic!() };
        assert_eq!(vs, VsSystem { ppu: VsPpu::Rp2c04(3), protection: VsProtection::TkoBoxing, ..VsSystem::PLAIN });
        // Super Mario Bros. switches CHR and needs its board.
        assert_eq!(known(0, 2, 2, 0x98E3_C75A).mapper, 99);
        // Slalom and Castlevania run on the boards their headers name, and
        // did before: the table adds the cabinet.
        for (mapper, prg, chr, crc) in [(0, 2, 1, 0x9AE2_BAA0), (2, 8, 0, 0xFFBE_F374)] {
            let info = known(mapper, prg, chr, crc);
            assert_eq!((info.mapper, info.mirroring), (mapper.into(), Mirroring::FourScreen));
            assert!(matches!(info.console_type, ConsoleType::VsSystem(vs) if vs.ppu == VsPpu::Rp2c04(2)));
        }
        // A NES 2.0 header is the authority.
        let mut data = image(99, 2, 2, Some((0, 0)));
        force_crc(&mut data[16..], 0x98E3_C75A);
        assert_eq!(super::tests::vs(&data), VsSystem::PLAIN);
    }

    #[test]
    fn dumps_are_listed_once() {
        for (i, dump) in DUMPS.iter().enumerate() {
            assert!(DUMPS[..i].iter().all(|other| other.0 != dump.0), "{:08X}", dump.0);
        }
    }

    #[test]
    fn two_programs_in_an_image_mean_a_dualsystem() {
        let mut dual = image(99, 4, 4, Option::None);
        dual[16 + 0x7FFD] = 0x80;
        assert!(!vs(&dual).dual);
        dual[16 + 0xFFFD] = 0x80;
        assert!(vs(&dual).dual);
        let mut dual = image(99, 3, 2, Option::None);
        dual[16 + 0xBFFD] = 0xC0;
        assert!(!vs(&dual).dual);
        dual[16 + 0x5FFD] = 0xC0;
        assert!(vs(&dual).dual);
        // Gumshoe: a program of 32 KiB, one more bank, and an empty socket.
        let mut gumshoe = image(99, 3, 2, Option::None);
        gumshoe[16 + 0x7FFD] = 0x80;
        gumshoe[16 + 0xA000..16 + 0xC000].fill(0xFF);
        assert!(!vs(&gumshoe).dual);
    }

    #[test]
    fn sunsoft4_cabinet_cannot_index_past_its_two_nt_registers() {
        let mut data = image(68, 2, 16, Some((0, 4)));
        data[16..21].copy_from_slice(&[0xa9, 0x10, 0x8d, 0, 0xe0]);
        data[16 + 0x7ffc..16 + 0x7ffe].copy_from_slice(&[0, 0x80]);

        let (_, mut m) = crate::load(&data).unwrap();
        m.cpu_write(0xe000, 0x10);

        assert_eq!(
            m.base().nt_map,
            [0, 1, 2, 3].map(crate::NtSource::Ciram)
        );
    }
}
