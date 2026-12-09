//! From a game file to a running console. Every front end loads through
//! here: cartridges (iNES / NES 2.0), Famicom Disk System images (which
//! also need the BIOS) and the PAL guess from a European file name.

use std::fmt;
use std::path::Path;

use crate::Nes;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadError {
    /// A Famicom Disk System image, and no BIOS to run it with.
    NeedsFdsBios,
    /// Not a game this emulator can run: a damaged header, an unsupported
    /// board, a BIOS of the wrong size, ...
    Invalid(String),
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LoadError::NeedsFdsBios => f.write_str(
                "This Famicom Disk System game needs the FDS BIOS. Put disksys.rom next to the game \
                 (or in a folder above it) or next to claude-nes, or set NES_FDS_BIOS.",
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

/// Build and power on a console for `data`. `file_name` only matters for
/// iNES 1.0 cartridges: see [`Nes::apply_name_region`].
pub fn load_game(data: &[u8], file_name: &str, fds_bios: Option<&[u8]>) -> Result<Nes, LoadError> {
    let mut nes = if crate::is_disk_image(data) {
        Nes::from_disk(data, fds_bios.ok_or(LoadError::NeedsFdsBios)?)
    } else {
        Nes::from_rom(data)
    }
    .map_err(LoadError::Invalid)?;
    nes.apply_name_region(file_name);
    Ok(nes)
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
/// folders above it, else one next to this program.
pub fn find_fds_bios(game: &Path) -> Option<Vec<u8>> {
    let mut candidates: Vec<std::path::PathBuf> =
        std::env::var_os("NES_FDS_BIOS").map(Into::into).into_iter().collect();
    candidates.extend(game.ancestors().skip(1).take(4).map(|dir| dir.join("disksys.rom")));
    if let Some(dir) = std::env::current_exe().ok().as_deref().and_then(Path::parent) {
        candidates.push(dir.join("disksys.rom"));
    }
    candidates.iter().find_map(|p| std::fs::read(p).ok())
}

/// True when a ROM file name carries a European-only region tag:
/// "(E)", "(Europe)", "(EU)" or "(PAL)", alone or with other European
/// countries ("(Europe, Australia)"). "(UE)", "(USA, Europe)" and "(W)" are
/// not: those cartridges ran on NTSC consoles too.
pub fn name_suggests_pal(file_name: &str) -> bool {
    const PAL: [&str; 4] = ["e", "europe", "eu", "pal"];
    const EUROPEAN: [&str; 8] = ["australia", "germany", "france", "spain", "italy", "uk", "sweden", "netherlands"];
    file_name.split('(').skip(1).filter_map(|s| s.split(')').next()).any(|group| {
        let parts: Vec<String> = group.split(',').map(|p| p.trim().to_ascii_lowercase()).collect();
        parts.iter().any(|p| PAL.contains(&p.as_str()))
            && parts.iter().all(|p| PAL.contains(&p.as_str()) || EUROPEAN.contains(&p.as_str()))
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
    fn european_only_tags_suggest_pal() {
        for name in ["Tennis (E) [!].nes", "Mario Bros. (E) (PRG0) [!].nes", "Elite (Europe).nes", "X (PAL).nes", "Y (Europe, Australia).nes"] {
            assert!(name_suggests_pal(name), "{name}");
        }
        for name in ["Holy Diver (UE) (CE).nes", "Star Wars (W) (AM).nes", "Z (USA, Europe).nes", "Contra (J) [!].nes", "Eagle (Elite).nes", "Plain.nes"] {
            assert!(!name_suggests_pal(name), "{name}");
        }
    }

    #[test]
    fn a_european_file_name_makes_an_ines1_cartridge_pal() {
        let nes = load_game(&cartridge(), "Game (E).nes", None).unwrap();
        assert_eq!(nes.region, crate::Region::Pal);
        let nes = load_game(&cartridge(), "Game (U).nes", None).unwrap();
        assert_eq!(nes.region, crate::Region::Ntsc);
    }
}
