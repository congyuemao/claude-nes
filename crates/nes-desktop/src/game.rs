//! A running cartridge and the last battery image successfully written to disk.

use nes_core::{BatteryFit, Nes};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub struct Game {
    pub nes: Nes,
    pub name: String,
    rom_path: PathBuf,
    last_save: Option<Vec<u8>>,
    backup_needed: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum SaveKind {
    State,
    Battery,
}

impl SaveKind {
    pub fn from_path(path: &Path) -> Option<Self> {
        match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "sav" | "srm" => Some(Self::Battery),
            "state" | "state1" | "state2" | "state3" | "state4" => Some(Self::State),
            _ => None,
        }
    }
}

impl Game {
    pub fn load(path: &Path) -> Result<Self, String> {
        let rom = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut nes =
            nes_core::load_game_at(path, &rom).map_err(|e| format!("{}: {e}", path.display()))?;
        let save_path = path.with_added_extension("sav");
        let mut last_save = None;
        let mut backup_needed = false;
        if nes.battery_ram().is_some() {
            match fs::read(&save_path) {
                Ok(bytes) => {
                    backup_needed = nes.load_battery_ram(&bytes) != BatteryFit::Exact;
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
            backup_needed,
        })
    }

    pub fn save_state(&self, slot: u8) -> Result<(), String> {
        let path = self.rom_path.with_added_extension(format!("state{slot}"));
        replace_save(&path, &self.nes.save_state()).map_err(|e| format!("{}: {e}", path.display()))
    }

    pub fn load_state(&mut self, slot: u8) -> Result<(), String> {
        let path = self.rom_path.with_added_extension(format!("state{slot}"));
        self.load_state_file(&path)
    }

    fn load_state_file(&mut self, path: &Path) -> Result<(), String> {
        let bytes = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        self.nes.load_state(&bytes)
    }

    pub fn import(&mut self, path: &Path, kind: SaveKind) -> Result<&'static str, String> {
        if kind == SaveKind::State {
            self.load_state_file(path)?;
            return Ok("Loaded imported state");
        }
        if self.nes.battery_ram().is_none() {
            return Err("This game has no battery save.".into());
        }
        // A failed read must leave the existing backup intact.
        let bytes = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        self.save()?; // so the backup has the latest progress
        backup_save(&self.rom_path.with_added_extension("sav"))?;
        let notice = match self.nes.load_battery_ram(&bytes) {
            BatteryFit::Refused => return Err("Wrong battery save size. No data loaded.".into()),
            BatteryFit::Partial => "Save size differs. Loaded the part that fits and reset.",
            BatteryFit::Exact => "Imported battery save and reset",
        };
        self.nes.reset();
        self.backup_needed = false;
        // An explicit import must create the file even if RAM hasn't changed.
        self.last_save = None;
        self.save()?;
        Ok(notice)
    }

    pub fn save(&mut self) -> Result<(), String> {
        let Some(ram) = self.nes.battery_ram() else {
            return Ok(());
        };
        if self.last_save.as_deref() != Some(ram) {
            let path = self.rom_path.with_added_extension("sav");
            if self.backup_needed {
                backup_save(&path)?;
                self.backup_needed = false;
            }
            replace_save(&path, ram).map_err(|e| format!("{}: {e}", path.display()))?;
            self.last_save = Some(ram.to_vec());
        }
        Ok(())
    }
}

fn backup_save(path: &Path) -> Result<(), String> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    let backup = path.with_added_extension("bak");
    replace_save(&backup, &bytes).map_err(|e| format!("{}: {e}", backup.display()))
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
    fn recognizes_only_save_extensions() {
        for ext in ["sav", "SRM", "SaV"] {
            let path = PathBuf::from(format!("a.{ext}"));
            assert_eq!(SaveKind::from_path(&path), Some(SaveKind::Battery));
        }
        for ext in ["state", "state1", "state2", "state3", "STATE4"] {
            let path = PathBuf::from(format!("a.{ext}"));
            assert_eq!(SaveKind::from_path(&path), Some(SaveKind::State));
        }
        for name in ["a.nes", "a.sav.bak", "a.state0", "a.state5", "a.state12"] {
            assert_eq!(SaveKind::from_path(Path::new(name)), None);
        }
    }

    fn battery_game(test: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nes-{test}-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let rom = dir.join("test.nes");
        let mut image = vec![0; 16 + 0x4000];
        image[..4].copy_from_slice(b"NES\x1a");
        image[4] = 1;
        image[6] = 2;
        fs::write(&rom, image).unwrap();
        rom
    }

    #[test]
    fn battery_import_backs_up_and_writes_even_unchanged_ram() {
        let rom = battery_game("battery-import");
        let save = rom.with_added_extension("sav");
        let backup = save.with_added_extension("bak");
        let file = rom.with_added_extension("srm");
        let mut game = Game::load(&rom).unwrap();
        let initial = game.nes.battery_ram().unwrap().to_vec();
        fs::write(&file, &initial).unwrap();
        game.import(&file, SaveKind::Battery).unwrap();
        assert_eq!(fs::read(&save).unwrap(), initial);
        assert!(!backup.exists());
        let changed = initial[0] ^ 0xff;
        fs::write(&file, [changed]).unwrap();
        game.import(&file, SaveKind::Battery).unwrap();
        assert_eq!(fs::read(&backup).unwrap(), initial);
        let written = fs::read(&save).unwrap();
        assert_eq!(written[0], changed);
        assert_eq!(&written[1..], &initial[1..]);
        fs::write(&file, []).unwrap();
        assert!(game.import(&file, SaveKind::Battery).is_err());
        assert_eq!(fs::read(&save).unwrap(), written);
        assert_eq!(game.nes.battery_ram().unwrap(), written.as_slice());
        fs::remove_dir_all(rom.parent().unwrap()).unwrap();
    }

    #[test]
    fn mismatched_saves_are_preserved_before_first_write_only() {
        let rom = battery_game("battery-backup");
        let save = rom.with_added_extension("sav");
        let backup = save.with_added_extension("bak");
        for original in [vec![1, 2], vec![]] {
            fs::write(&save, &original).unwrap();
            let mut game = Game::load(&rom).unwrap();
            game.save().unwrap();
            assert_eq!(fs::read(&save).unwrap(), original);
            assert!(!backup.exists());
            let len = game.nes.battery_ram().unwrap().len();
            for byte in [3, 4] {
                let ram = vec![byte; len];
                assert_eq!(game.nes.load_battery_ram(&ram), BatteryFit::Exact);
                game.save().unwrap();
                assert_eq!(fs::read(&save).unwrap(), ram);
                assert_eq!(fs::read(&backup).unwrap(), original);
            }
            fs::remove_file(&backup).unwrap();
        }
        fs::remove_dir_all(rom.parent().unwrap()).unwrap();
    }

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
        let imported = dir.join("browser.state");
        fs::copy(rom.with_added_extension("state2"), &imported).unwrap();
        game.import(&imported, SaveKind::State).unwrap();
        assert_eq!(game.nes.a, 2);
        fs::remove_file(imported).unwrap();
        fs::remove_file(rom.with_added_extension("state1")).unwrap();
        fs::remove_file(rom.with_added_extension("state2")).unwrap();
        fs::remove_file(rom).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
