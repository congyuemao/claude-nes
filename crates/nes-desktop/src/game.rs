//! A running game and its files: battery save, state slots and imports.

use crate::battery::{Battery, SaveError};
use crate::files;
use nes_core::{BatteryFit, Nes};
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Loading a state again within five minutes of play (in frames) is a retry.
const RETRY: u64 = 5 * 60 * 60;

pub struct Game {
    pub nes: Nes,
    pub name: String,
    rom_path: PathBuf,
    /// `None` for a game that does not save by itself.
    battery: Option<Battery>,
    /// The PPU's frame count when a state was last loaded.
    state_loaded_at: Option<u64>,
    /// Hashes of the states this window has saved in slots 1 to 4.
    slots: [Option<u64>; 4],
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
        let extension = |path: &Path| Some(path.extension()?.to_str()?.to_ascii_lowercase());
        let mut kind = extension(path)?;
        // The backups that this player makes: `.sav.bak`, `.sav.bak2`, `.state1.bak`.
        if kind.strip_prefix("bak").is_some_and(|number| number.bytes().all(|b| b.is_ascii_digit())) {
            kind = extension(Path::new(path.file_stem()?))?;
        }
        match kind.as_str() {
            "sav" | "srm" => Some(Self::Battery),
            "state" | "state1" | "state2" | "state3" | "state4" => Some(Self::State),
            _ => None,
        }
    }
}

fn read_save(path: &Path) -> Result<Vec<u8>, String> {
    files::read_save(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn hash(bytes: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}

/// Power on the game in the file `path`, without its save.
pub fn open_rom(path: &Path) -> Result<Nes, String> {
    let error = |e: String| format!("{}: {e}", path.display());
    let data = fs::read(path).map_err(|e| error(e.to_string()))?;
    nes_core::load_game_at(path, &data).map_err(|e| error(e.to_string()))
}

impl Game {
    pub fn load(path: &Path) -> Result<Self, String> {
        let mut nes = open_rom(path)?;
        let (mut battery, mut save_refused) = (None, false);
        // Reading works without a turn, too: a save is always a complete file.
        let turn = files::lock(files::QUICK).ok();
        if let Some(turn) = &turn {
            files::remove_leftovers(files::folder(path), turn);
        }
        if nes.battery_ram().is_some() {
            let save_path = Battery::path_for(path);
            let bytes = files::read(&save_path).map_err(|e| format!("{}: {e}", save_path.display()))?;
            // Another disk game's, if the file of this one has been replaced.
            let fit = bytes.as_ref().map(|bytes| match nes.is_battery_of_another_game(bytes) {
                true => BatteryFit::Refused,
                false => nes.load_battery_ram(bytes),
            });
            save_refused = fit == Some(BatteryFit::Refused);
            let misfit = fit.is_some_and(|fit| fit != BatteryFit::Exact);
            battery = nes.battery_ram().map(|ram| Battery::new(path, bytes, ram, misfit));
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
            battery,
            state_loaded_at: None,
            slots: [None; 4],
            save_refused,
        })
    }

    /// Where to save if the game's folder cannot be written.
    pub fn set_spare_folder(&mut self, folder: Option<PathBuf>) {
        if let Some(battery) = &mut self.battery {
            battery.spare_folder = folder;
        }
    }

    pub fn save_state(&mut self, slot: u8) -> Result<(), String> {
        let path = self.rom_path.with_added_extension(format!("state{slot}"));
        let state = self.nes.save_state();
        let own = &mut self.slots[usize::from(slot) - 1];
        let error = |e| format!("{}: {e}", path.display());
        let turn = files::lock(files::PATIENT)?;
        let new = files::prepare(&path, &state, &turn).map_err(error)?;
        // Another window or an earlier session may have left something here
        // that the player has forgotten about.
        let backup = files::beside(&self.rom_path, &format!(".state{slot}.bak"));
        let mut older = None;
        if let Some(old) = files::read(&path).map_err(error)?.filter(|old| *own != Some(hash(old))) {
            older = files::read(&backup).ok().flatten();
            files::replace_own(&backup, &old, &turn).map_err(|e| format!("{}: {e}", backup.display()))?;
        }
        if let Err(e) = new.finish() {
            // The slot still has its state, so the backup can go back to what
            // it was: that may be the only copy.
            if let Some(older) = older {
                let _ = files::replace_own(&backup, &older, &turn);
            }
            return Err(error(e));
        }
        *own = Some(hash(&state));
        Ok(())
    }

    pub fn load_state(&mut self, slot: u8) -> Result<(), String> {
        let path = self.rom_path.with_added_extension(format!("state{slot}"));
        self.apply_state(&read_save(&path)?)
    }

    /// A state also puts back what the game had saved at the time. Whatever
    /// that replaces is kept.
    fn apply_state(&mut self, state: &[u8]) -> Result<(), String> {
        let ram = self.nes.battery_ram().map(<[u8]>::to_vec);
        let frame = self.nes.ppu.frame_count;
        self.nes.load_state(state)?;
        let brief = self.state_loaded_at.is_some_and(|start| frame.saturating_sub(start) < RETRY);
        if ram.as_deref() != self.nes.battery_ram() {
            if let (Some(battery), Some(ram)) = (&mut self.battery, ram) {
                battery.state_loaded(ram, brief);
            }
        }
        self.state_loaded_at = Some(self.nes.ppu.frame_count);
        Ok(())
    }

    /// Load a state or battery save from any file. Returns what to tell the
    /// player, and a [`SaveError::Moved`] if the progress went to a copy.
    pub fn import(&mut self, path: &Path, kind: SaveKind) -> Result<(&'static str, Option<SaveError>), String> {
        let bytes = read_save(path)?;
        if kind == SaveKind::State {
            self.apply_state(&bytes)?;
            return Ok(("Loaded imported state", None));
        }
        let (Some(battery), Some(current)) = (&mut self.battery, self.nes.battery_ram().map(<[u8]>::to_vec)) else {
            return Err("This game has no battery save. (这个游戏本身没有存档功能。)".into());
        };
        if self.nes.is_battery_of_another_game(&bytes) {
            return Err("This save is the disk of another game. No data loaded. (这是另一张磁碟的存档，未做更改。)".into());
        }
        // Only to see what the game makes of the file. If then something
        // cannot be written, the game just goes on.
        let now = self.nes.save_state();
        let fit = self.nes.load_battery_ram(&bytes);
        let imported = self.nes.battery_ram().map(<[u8]>::to_vec).unwrap_or_default();
        self.nes.load_state(&now)?;
        let notice = match fit {
            BatteryFit::Refused => return Err("Wrong battery save size. No data loaded. (存档大小不符，未做更改。)".into()),
            BatteryFit::Partial => "Save size differs. Loaded the part that fits and reset.",
            BatteryFit::Exact => "Imported battery save and reset",
        };
        let moved = battery.import(&current, &imported).map_err(|e| e.to_string())?;
        let _ = self.nes.load_battery_ram(&imported);
        self.nes.reset();
        self.state_loaded_at = None;
        Ok((notice, moved))
    }

    /// Save before the game goes away.
    pub fn save(&mut self) -> Result<(), SaveError> {
        match (&mut self.battery, self.nes.battery_ram()) {
            (Some(battery), Some(ram)) => battery.leave(ram, files::PATIENT),
            _ => Ok(()),
        }
    }

    /// After [`save`](Self::save), if the game goes on nevertheless.
    pub fn stay(&mut self) {
        if let Some(battery) = &mut self.battery {
            battery.stay();
        }
    }

    /// Save while the game goes on, waiting at most `wait` for another window.
    pub fn save_within(&mut self, wait: Duration) -> Result<(), SaveError> {
        match (&mut self.battery, self.nes.battery_ram()) {
            (Some(battery), Some(ram)) => battery.save(ram, wait),
            _ => Ok(()),
        }
    }

    /// Save to a new file because [`save`](Self::save) keeps failing.
    pub fn save_copy(&mut self) -> Result<PathBuf, SaveError> {
        match (&mut self.battery, self.nes.battery_ram()) {
            (Some(battery), Some(ram)) => battery.save_copy(ram),
            _ => Err(SaveError::Failed("This game has no battery save.".into())),
        }
    }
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
        for name in ["a.nes", "a.nes.bak", "a.sav.back", "a.sav.bakx", "a.state0", "a.state5", "a.state12"] {
            assert_eq!(SaveKind::from_path(Path::new(name)), None);
        }
    }

    /// A game with 8 KiB of battery RAM that never touches it, in a new
    /// folder. The folder "system-temp" in there holds the lock.
    pub fn battery_game(test: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nes-{test}-{}", std::process::id()));
        fs::create_dir_all(dir.join("system-temp")).unwrap();
        files::set_lock_folder(dir.join("system-temp"));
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
    fn the_disk_of_another_game_is_not_imported() {
        let folder = battery_game("disk-import").parent().unwrap().to_owned();
        fs::write(folder.join("disksys.rom"), [0xea; 0x2000]).unwrap();
        let [one, other] = (*b"12").map(|name| {
            let mut side = b"\x01*NINTENDO-HVC*\x01".to_vec();
            side.extend([name; 3]);
            side.resize(65500, 0);
            let path = folder.join(format!("{}.fds", char::from(name)));
            fs::write(&path, side).unwrap();
            path
        });
        let mut game = Game::load(&one).unwrap();
        let before = game.nes.battery_ram().unwrap().to_vec();
        let file = folder.join("taken along.sav");
        fs::write(&file, Game::load(&other).unwrap().nes.battery_ram().unwrap()).unwrap();
        assert!(game.import(&file, SaveKind::Battery).unwrap_err().contains("another game"));
        assert!(game.nes.battery_ram().unwrap() == before);
        assert!(!one.with_added_extension("sav").exists());
        let mut played = before.clone();
        *played.last_mut().unwrap() = 0x5a;
        fs::write(&file, &played).unwrap();
        game.import(&file, SaveKind::Battery).unwrap();
        assert!(fs::read(one.with_added_extension("sav")).unwrap() == played);
        fs::remove_dir_all(folder).unwrap();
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
