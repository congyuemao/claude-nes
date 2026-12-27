//! From a game file to a running console. Every front end loads through
//! here: cartridges (iNES / NES 2.0), Famicom Disk System images (which
//! also need the BIOS) and the PAL guess from a European file name.

use std::fmt;
use std::path::Path;

use nes_cart::Refusal;

use crate::Nes;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadError {
    /// A Famicom Disk System image, and no BIOS to run it with.
    NeedsFdsBios,
    /// Not a game this emulator can run: a damaged header, an unsupported
    /// board, a BIOS of the wrong size, ... The text is for the player;
    /// [`refusal`] has the same reason to match on.
    Invalid(String),
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LoadError::NeedsFdsBios => f.write_str(
                "This Famicom Disk System game needs the FDS BIOS. Put disksys.rom next to the game \
                 (or in a folder above it) or next to claude-nes, or set NES_FDS_BIOS. \
                 这个磁碟机游戏需要磁碟机的 BIOS：请把 disksys.rom 放在游戏旁边（或上级文件夹里），或放在 claude-nes 旁边。",
            ),
            LoadError::Invalid(e) => f.write_str(e),
        }
    }
}

impl std::error::Error for LoadError {}

impl From<LoadError> for String {
    fn from(e: LoadError) -> String {
        e.to_string()
    }
}

/// Build and power on a console for `data`. The file name only matters for
/// cartridges with an iNES 1.0 header, which rarely say whether a game was
/// made for PAL: like FCEUX, take a European-only tag in the name as PAL.
pub fn load_game(data: &[u8], file_name: &str, fds_bios: Option<&[u8]>) -> Result<Nes, LoadError> {
    if crate::is_disk_image(data) {
        return Nes::from_disk(data, fds_bios.ok_or(LoadError::NeedsFdsBios)?).map_err(LoadError::Invalid);
    }
    let (info, cart) =
        nes_cart::load_as(data, name_suggests_pal(file_name)).map_err(|e| LoadError::Invalid(e.to_string()))?;
    let mut nes = Nes::new(&info, cart);
    nes.connect_keyboard(crate::keyboard::wanted(data, info.crc32));
    nes.set_famicom_paddle(nes_cart::db::famicom_paddle(data, &info));
    if nes_cart::db::needs_ram_pattern(&info) {
        nes.fill_ram_like_a_famicom();
    }
    Ok(nes)
}

/// Why the cartridge image `data` does not run, or `None` if it does: the
/// reason behind the text of [`LoadError::Invalid`]. A disk image always
/// answers [`Refusal::NeedsFdsBios`].
pub fn refusal(data: &[u8]) -> Option<Refusal> {
    nes_cart::load(data).err()
}

/// [`load_game`] for `data` read from `path`, with the BIOS from
/// [`find_fds_bios`] when it is a disk image.
pub fn load_game_at(path: &Path, data: &[u8]) -> Result<Nes, LoadError> {
    let bios = if crate::is_disk_image(data) { find_fds_bios(path) } else { None };
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    load_game(data, &name, bios.as_deref())
}

/// The 8 KiB FDS BIOS for the game at `game`: the file named by
/// `$NES_FDS_BIOS`, else a `disksys.rom` next to the game or up to three
/// folders above it, else one next to this program. One that can't be a BIOS
/// only counts if there is no other, for the message about it.
pub fn find_fds_bios(game: &Path) -> Option<Vec<u8>> {
    let mut candidates: Vec<std::path::PathBuf> =
        std::env::var_os("NES_FDS_BIOS").map(Into::into).into_iter().collect();
    candidates.extend(game.ancestors().skip(1).take(4).map(|dir| dir.join("disksys.rom")));
    if let Some(dir) = std::env::current_exe().ok().as_deref().and_then(Path::parent) {
        candidates.push(dir.join("disksys.rom"));
    }
    // Reading a pipe with that name would never end.
    let mut found: Vec<Vec<u8>> = candidates.iter().filter(|p| p.is_file()).filter_map(|p| std::fs::read(p).ok()).collect();
    let good = found.iter().position(|file| crate::can_be_bios(file)).unwrap_or(0);
    (good < found.len()).then(|| found.swap_remove(good))
}

/// True when a ROM file name carries a tag that names only PAL regions: Europe,
/// one of its countries or Australia, written out ("(Europe)", "(Germany)",
/// "(Europe, Australia)") or as the letters of the GoodNES names ("(E)", "(G)").
/// NesCartDB has every dump of the licensed library with such a tag on PAL
/// boards only. "(UE)", "(USA, Europe)" and "(W)" are not such tags: those
/// cartridges ran on NTSC consoles too.
pub fn name_suggests_pal(file_name: &str) -> bool {
    const PAL: [&str; 27] = [
        "pal", "e", "eu", "europe", "a", "australia", "f", "france", "g", "germany", "i", "ita", "italy", "s", "spa",
        "spain", "sw", "swe", "sweden", "nl", "netherlands", "uk", "united kingdom", "norway", "denmark",
        "finland", "scandinavia",
    ];
    file_name.split('(').skip(1).filter_map(|s| s.split(')').next()).any(|group| {
        group.split(',').all(|part| PAL.contains(&part.trim().to_ascii_lowercase().as_str()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cartridge() -> Vec<u8> {
        let mut rom = vec![0; 16 + 0x4000];
        rom[..5].copy_from_slice(b"NES\x1a\x01");
        rom
    }

    #[test]
    fn disk_images_ask_for_the_bios_and_cartridges_do_not() {
        let mut disk = b"FDS\x1a\x01".to_vec();
        disk.resize(16, 0);
        disk.push(1);
        disk.extend_from_slice(b"*NINTENDO-HVC*");
        disk.resize(16 + 65500, 0);
        assert_eq!(load_game(&disk, "a.fds", None).err(), Some(LoadError::NeedsFdsBios));
        assert!(load_game(&disk, "a.fds", Some(&[0; 0x2000])).is_ok());
        assert!(matches!(load_game(&disk, "a.fds", Some(&[0; 100])), Err(LoadError::Invalid(_))));
        assert!(load_game(&cartridge(), "a.nes", None).is_ok());
    }

    #[test]
    fn a_wrong_bios_near_the_game_does_not_hide_a_good_one() {
        let dir = std::env::temp_dir().join(format!("nes-bios-{}", std::process::id()));
        let games = dir.join("games");
        std::fs::create_dir_all(&games).unwrap();
        let mut disk = b"\x01*NINTENDO-HVC*".to_vec();
        disk.resize(65500, 0);
        std::fs::write(games.join("disksys.rom"), vec![0; 0x2010]).unwrap(); // With a header, as in some dumps.
        std::fs::write(dir.join("disksys.rom"), [0xEA; 0x2000]).unwrap();
        let result = load_game_at(&games.join("a.fds"), &disk).map(|_| ());
        std::fs::remove_file(dir.join("disksys.rom")).unwrap();
        let without = load_game_at(&games.join("a.fds"), &disk).err();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(result, Ok(()));
        assert!(matches!(without, Some(LoadError::Invalid(why)) if why.contains("8208")));
    }

    #[test]
    fn a_refused_cartridge_has_a_text_and_a_reason() {
        let mut unknown = cartridge();
        (unknown[6], unknown[7]) = (0x30, 0xA0);
        let Err(LoadError::Invalid(text)) = load_game(&unknown, "a.nes", None) else { panic!("not refused") };
        let reason = refusal(&unknown).unwrap();
        assert_eq!(text, reason.to_string());
        assert!(matches!(reason, Refusal::UnsupportedBoard { mapper: 163, .. }), "{reason:?}");
        assert_eq!(refusal(&cartridge()), None);
    }

    /// A PlayChoice-10 dump is the ordinary game followed by the cabinet's
    /// instructions (8 KiB INST ROM and two 16-byte PROMs).
    #[test]
    fn a_playchoice_10_dump_plays_as_the_game_inside() {
        let mut plain = cartridge();
        plain[5] = 1;
        plain.resize(16 + 0x6000, 0x3C);
        // LDA #$1E, STA $2001, INC $00, JMP $8005 at $8000, which is $C000 too.
        plain[16..16 + 10].copy_from_slice(&[0xA9, 0x1E, 0x8D, 0x01, 0x20, 0xE6, 0x00, 0x4C, 0x05, 0x80]);
        plain[16 + 0x3FFD] = 0x80;
        for nes2 in [false, true] {
            let mut game = plain.clone();
            game[7] = if nes2 { 8 } else { 0 };
            let mut arcade = game.clone();
            arcade[7] |= 2;
            if nes2 {
                arcade[14] = 3;
            }
            arcade.extend(std::iter::repeat_n(0xA5, 0x2000 + 32));
            let [mut game, mut arcade] = [game, arcade].map(|data| load_game(&data, "a.nes", None).unwrap());
            for _ in 0..3 {
                game.run_frame();
                arcade.run_frame();
            }
            assert!(game.peek(0) > 0);
            assert!(game.save_state() == arcade.save_state());
        }
    }

    #[test]
    fn the_header_chooses_between_the_two_arkanoid_paddles() {
        use crate::InputDevice;
        for (nes2, device, famicom) in [(8, 0x10, true), (8, 0x11, true), (8, 0x0F, false), (0, 0x10, false)] {
            let mut image = cartridge();
            (image[7], image[15]) = (nes2, device);
            // LDA $4016, STA $00, and a jump back.
            image[16..24].copy_from_slice(&[0xAD, 0x16, 0x40, 0x85, 0x00, 0x4C, 0x00, 0x80]);
            image[16 + 0x3FFD] = 0x80;
            let mut nes = load_game(&image, "a.nes", None).unwrap();
            nes.set_device(1, InputDevice::Vaus);
            nes.set_vaus(1, 128, true);
            nes.run_frame();
            assert_eq!(nes.peek(0) & 0x1E, if famicom { 2 } else { 0 }, "{nes2} {device:X}");
        }
    }

    #[test]
    fn european_only_tags_suggest_pal() {
        for name in ["Tennis (E) [!].nes", "Mario Bros. (E) (PRG0) [!].nes", "Elite (Europe).nes", "X (PAL).nes", "Y (Europe, Australia).nes",
            "Maniac Mansion (G) [!].nes", "Shadowgate (Swe) [!].nes", "Rollerball (A) [!].nes", "Tecmo Cup (S).nes",
            "Kirby's Adventure (F) [!].nes", "Asterix (Germany).nes", "Banana Prince (Germany) (Rev 1).nes"] {
            assert!(name_suggests_pal(name), "{name}");
        }
        for name in ["Holy Diver (UE) (CE).nes", "Star Wars (W) (AM).nes", "Z (USA, Europe).nes", "Contra (J) [!].nes", "Eagle (Elite).nes", "Plain.nes", "Game (En,Fr,De).nes", "Demo (PRG0) (V1.2).nes",
            "Game (USA, Australia).nes", "Tetris (Rev A).nes", "Empty ().nes"] {
            assert!(!name_suggests_pal(name), "{name}");
        }
    }

    #[test]
    fn a_european_file_name_makes_an_ines1_cartridge_pal() {
        let nes = load_game(&cartridge(), "Game (E).nes", None).unwrap();
        assert_eq!(nes.region, crate::Region::Pal);
        let nes = load_game(&cartridge(), "Game (U).nes", None).unwrap();
        assert_eq!(nes.region, crate::Region::Ntsc);

        // The same console as with a header that says so.
        let mut marked = cartridge();
        marked[9] = 1;
        let mut arcade = cartridge();
        arcade[7] = 1;
        assert_eq!(load_game(&arcade, "Game (E).nes", None).unwrap().region, crate::Region::Ntsc);
        let named = load_game(&cartridge(), "Game (E).nes", None).unwrap();
        let marked = load_game(&marked, "Game.nes", None).unwrap();
        assert!(named.save_state() == marked.save_state());
    }

    #[test]
    fn disk_games_are_never_pal() {
        let mut disk = b"\x01*NINTENDO-HVC*".to_vec();
        disk.resize(65500, 0);
        let nes = load_game(&disk, "Game (E).fds", Some(&[0; 0x2000])).unwrap();
        assert_eq!(nes.region, crate::Region::Ntsc);
    }
}
