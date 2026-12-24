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
    /// The `.sav` next to the game does not fit it and was left alone.
    pub save_refused: bool,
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

/// Power on the game in the file `path`, without its save.
pub fn open_rom(path: &Path) -> Result<Nes, String> {
    let rom = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    nes_core::load_game_at(path, &rom).map_err(|e| format!("{}: {e}", path.display()))
}

impl Game {
    pub fn load(path: &Path) -> Result<Self, String> {
        let mut nes = open_rom(path)?;
        let save_path = path.with_added_extension("sav");
        let mut last_save = None;
        let (mut backup_needed, mut save_refused) = (false, false);
        if nes.battery_ram().is_some() {
            match fs::read(&save_path) {
                Ok(bytes) => {
                    let fit = nes.load_battery_ram(&bytes);
                    backup_needed = fit != BatteryFit::Exact;
                    save_refused = fit == BatteryFit::Refused;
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
            save_refused,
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
        let Some(current) = self.nes.battery_ram().map(<[u8]>::to_vec) else {
            return Err("This game has no battery save.".into());
        };
        let bytes = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let notice = match self.nes.load_battery_ram(&bytes) {
            BatteryFit::Refused => return Err("Wrong battery save size. No data loaded.".into()),
            BatteryFit::Partial => "Save size differs. Loaded the part that fits and reset.",
            BatteryFit::Exact => "Imported battery save and reset",
        };
        // Keep what the game had, including progress not written yet.
        let imported = self.nes.battery_ram().map(<[u8]>::to_vec).unwrap_or_default();
        let _ = self.nes.load_battery_ram(&current);
        self.save()?;
        backup_save(&self.rom_path.with_added_extension("sav"))?;
        let _ = self.nes.load_battery_ram(&imported);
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

/// Copy a save to `.bak`, or to `.bak2`, `.bak3`, ... if there are other
/// backups already: each may be the only copy of something.
fn backup_save(path: &Path) -> Result<(), String> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    let mut backup = path.with_added_extension("bak");
    let mut number = 1;
    loop {
        match fs::read(&backup) {
            Ok(old) if old == bytes => return Ok(()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return replace_save(&backup, &bytes).map_err(|e| format!("{}: {e}", backup.display()));
            }
            _ => {}
        }
        number += 1;
        backup = path.with_added_extension(format!("bak{number}"));
    }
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
pub mod tests {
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

    /// A game with 8 KiB of battery RAM that never touches it, in a new folder.
    pub fn battery_game(test: &str) -> PathBuf {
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
        assert_eq!(fs::read(&backup).unwrap(), initial);

        // Progress the game has not written yet goes into a second backup.
        let progress = vec![0x77; initial.len()];
        assert_eq!(game.nes.load_battery_ram(&progress), BatteryFit::Exact);
        fs::write(&file, &initial).unwrap();
        game.import(&file, SaveKind::Battery).unwrap();
        assert_eq!(fs::read(&save).unwrap(), initial);
        assert_eq!(fs::read(&backup).unwrap(), initial);
        assert_eq!(fs::read(save.with_added_extension("bak2")).unwrap(), progress);
        fs::remove_dir_all(rom.parent().unwrap()).unwrap();
    }

    #[test]
    fn an_import_keeps_a_save_that_never_fitted() {
        let rom = battery_game("battery-foreign");
        let save = rom.with_added_extension("sav");
        let foreign = vec![0x5a; 0x8000];
        fs::write(&save, &foreign).unwrap();
        let mut game = Game::load(&rom).unwrap();
        let progress = vec![0x33; game.nes.battery_ram().unwrap().len()];
        assert_eq!(game.nes.load_battery_ram(&progress), BatteryFit::Exact);
        let file = rom.with_added_extension("srm");
        let wanted = vec![0x44; progress.len()];
        fs::write(&file, &wanted).unwrap();
        game.import(&file, SaveKind::Battery).unwrap();
        assert_eq!(fs::read(&save).unwrap(), wanted);
        let backups = ["bak", "bak2"].map(|e| fs::read(save.with_added_extension(e)).unwrap());
        assert_eq!(backups, [foreign, progress]);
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
