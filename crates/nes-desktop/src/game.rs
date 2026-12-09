//! A running cartridge and the last battery image successfully written to disk.

use nes_core::Nes;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub struct Game {
    pub nes: Nes,
    pub name: String,
    rom_path: PathBuf,
    last_save: Option<Vec<u8>>,
}

impl Game {
    pub fn load(path: &Path) -> Result<Self, String> {
        let rom = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut nes = if nes_core::is_disk_image(&rom) {
            Nes::from_disk(&rom, &find_fds_bios(path)?)
        } else {
            nes_cart::load(&rom).map(|(info, mapper)| Nes::new(&info, mapper))
        }
        .map_err(|e| format!("{}: {e}", path.display()))?;
        nes.apply_name_region(&path.file_name().unwrap_or_default().to_string_lossy());
        let save_path = path.with_added_extension("sav");
        let mut last_save = None;
        if nes.battery_ram().is_some() {
            match fs::read(&save_path) {
                Ok(bytes) => {
                    nes.load_battery_ram(&bytes);
                    last_save = nes.battery_ram().map(<[u8]>::to_vec);
                }
                // Write a save only once the game changes the initial contents.
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    last_save = nes.battery_ram().map(<[u8]>::to_vec);
                }
                Err(e) => return Err(format!("{}: {e}", save_path.display())),
            }
        }
        let name = path
            .file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy()
            .into_owned();
        Ok(Self {
            nes,
            name,
            rom_path: path.to_owned(),
            last_save,
        })
    }

    pub fn save_state(&self, slot: u8) -> Result<(), String> {
        let path = self.rom_path.with_added_extension(format!("state{slot}"));
        replace_save(&path, &self.nes.save_state()).map_err(|e| format!("{}: {e}", path.display()))
    }

    pub fn load_state(&mut self, slot: u8) -> Result<(), String> {
        let path = self.rom_path.with_added_extension(format!("state{slot}"));
        let bytes = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        self.nes.load_state(&bytes)
    }

    pub fn save(&mut self) -> Result<(), String> {
        let Some(ram) = self.nes.battery_ram() else {
            return Ok(());
        };
        if self.last_save.as_deref() != Some(ram) {
            let path = self.rom_path.with_added_extension("sav");
            replace_save(&path, ram).map_err(|e| format!("{}: {e}", path.display()))?;
            self.last_save = Some(ram.to_vec());
        }
        Ok(())
    }
}

/// The 8 KiB Famicom Disk System BIOS, from `$NES_FDS_BIOS` or a
/// `disksys.rom` next to the game (or in a folder above it) or this program.
fn find_fds_bios(game: &Path) -> Result<Vec<u8>, String> {
    let mut candidates: Vec<PathBuf> = std::env::var_os("NES_FDS_BIOS").map(Into::into).into_iter().collect();
    candidates.extend(game.ancestors().skip(1).take(4).map(|dir| dir.join("disksys.rom")));
    if let Some(dir) = std::env::current_exe().ok().as_deref().and_then(Path::parent) {
        candidates.push(dir.join("disksys.rom"));
    }
    candidates.iter().find_map(|p| fs::read(p).ok()).ok_or_else(|| {
        "This Famicom Disk System game needs the FDS BIOS. Put disksys.rom next to the game or next to claude-nes."
            .to_owned()
    })
}

// Keep the previous save intact if writing or replacing it fails. The sibling
// file is on the same volume, so the final rename is atomic on Windows too.
fn replace_save(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let temp = path.with_added_extension(format!("{}.tmp", std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)?;
    let write_result = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    let result = write_result.and_then(|()| fs::rename(&temp, path));
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_slots_are_independent_and_can_be_replaced() {
        let dir = std::env::temp_dir().join(format!("nes-slot-test-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let rom = dir.join("test.nes");
        let mut image = vec![0; 16 + 0x4000];
        image[..4].copy_from_slice(b"NES\x1a");
        image[4] = 1;
        fs::write(&rom, image).unwrap();
        let mut game = Game::load(&rom).unwrap();
        game.nes.a = 1;
        game.save_state(1).unwrap();
        game.nes.a = 2;
        game.save_state(2).unwrap();
        game.nes.a = 3;
        game.save_state(1).unwrap();
        game.load_state(2).unwrap();
        assert_eq!(game.nes.a, 2);
        assert!(game.load_state(3).is_err());
        assert_eq!(game.nes.a, 2);
        game.load_state(1).unwrap();
        assert_eq!(game.nes.a, 3);
        fs::remove_file(rom.with_added_extension("state1")).unwrap();
        fs::remove_file(rom.with_added_extension("state2")).unwrap();
        fs::remove_file(rom).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
