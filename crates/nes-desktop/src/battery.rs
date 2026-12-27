//! What the game itself saves, and the file it is kept in.
//!
//! A window only replaces contents it knows: what it read, or wrote itself.
//! Anything else belongs to another window (or a sync tool, or the player) and
//! stays, and this window goes on in a file of its own.

use crate::files::{self, beside, Guard, Temporary};
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How many saves that a loaded state took the place of are kept.
const REPLACED: usize = 5;

#[derive(Debug)]
pub enum SaveError {
    /// The progress is safe in the new file `copy`, where this window keeps
    /// saving from now on. `file` has something else in it and was left alone.
    Moved { file: PathBuf, copy: PathBuf },
    /// Nothing was written.
    Failed(String),
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Moved { file, copy } => write!(
                f,
                "Another window or program changed\n{file}\nso it was left alone, and this window now saves to\n{copy}\n\
                 Nothing is lost. To go on from this window's progress another time, open the game and drop \
                 that file onto the window.\n\n\
                 另一个窗口或程序改过原来的存档，所以没有动它，这个窗口的进度改存到上面第二个文件。\
                 两份进度都在。以后想接着玩这一份，打开游戏后把那个文件拖进窗口即可。",
                file = file.display(),
                copy = copy.display()
            ),
            Self::Failed(e) => f.write_str(e),
        }
    }
}

impl std::error::Error for SaveError {}

fn failed(path: &Path) -> impl Fn(io::Error) -> SaveError + '_ {
    move |e| SaveError::Failed(format!("{}: {e}", path.display()))
}

/// The save of the game in one window.
pub struct Battery {
    rom: PathBuf,
    /// Where this window saves: next to the game, or the copy it moved to.
    path: PathBuf,
    /// The bytes of that file when this window last read or wrote it.
    known: Option<Vec<u8>>,
    /// The game's RAM at that moment. The two differ for a file of another size.
    clean: Vec<u8>,
    /// The file did not fit the game: keep it before the first write.
    misfit: bool,
    /// Progress that a loaded state took the place of, until it is written.
    replaced: Option<Replaced>,
    /// The last one written after only a short time of play.
    retry: Option<Vec<u8>>,
    /// This window wrote `known`.
    written: bool,
    /// The game has been put away, and somebody else may go on from `known`.
    left: bool,
    /// Where to put a copy if the game's own folder cannot be written.
    pub spare_folder: Option<PathBuf>,
}

struct Replaced {
    ram: Vec<u8>,
    brief: bool,
}

impl Battery {
    /// The file that belongs to a game.
    pub fn path_for(rom: &Path) -> PathBuf {
        rom.with_added_extension("sav")
    }

    /// `known` was read from the game's file, and `ram` is what the game made of it.
    pub fn new(rom: &Path, known: Option<Vec<u8>>, ram: &[u8], misfit: bool) -> Self {
        Self {
            rom: rom.to_owned(),
            path: Self::path_for(rom),
            known,
            clean: ram.to_vec(),
            misfit,
            replaced: None,
            retry: None,
            written: false,
            left: false,
            spare_folder: None,
        }
    }

    pub fn save(&mut self, ram: &[u8], wait: Duration) -> Result<(), SaveError> {
        // Until the game changes something there is nothing to write.
        if self.replaced.is_none() && self.clean == ram {
            return Ok(());
        }
        let turn = files::lock(wait).map_err(SaveError::Failed)?;
        self.save_in_turn(ram, &turn)
    }

    /// Save for the last time before the game goes away. The file can have been
    /// replaced after this window saved to it, by a player that writes without
    /// looking (up to v0.4.0) or by a sync tool. Then the progress exists only
    /// here, although nothing has changed since it was saved.
    pub fn leave(&mut self, ram: &[u8], wait: Duration) -> Result<(), SaveError> {
        if self.written && !self.left {
            let turn = files::lock(wait).map_err(SaveError::Failed)?;
            self.leave_in_turn(ram, &turn)?;
        } else {
            self.save(ram, wait)?;
        }
        self.left = true;
        Ok(())
    }

    /// The game goes on after all: the one to take its place does not open.
    pub fn stay(&mut self) {
        self.left = false;
    }

    fn leave_in_turn(&mut self, ram: &[u8], turn: &Guard) -> Result<(), SaveError> {
        self.save_in_turn(ram, turn)?;
        if self.written {
            let found = files::read(&self.path).map_err(failed(&self.path))?;
            if found.is_some() && found != self.known {
                return Err(self.move_to_copy(ram, turn)?);
            }
        }
        Ok(())
    }

    fn save_in_turn(&mut self, ram: &[u8], turn: &Guard) -> Result<(), SaveError> {
        self.keep_replaced(ram, turn)?;
        if self.clean == ram {
            return Ok(());
        }
        if !self.write_over_ours(ram, turn)? {
            return Err(self.move_to_copy(ram, turn)?);
        }
        self.wrote(ram);
        Ok(())
    }

    /// False if the file has something in it that this window does not know.
    fn write_over_ours(&self, ram: &[u8], turn: &Guard) -> Result<bool, SaveError> {
        let error = failed(&self.path);
        let ours = |found: &Option<Vec<u8>>| found.is_none() || *found == self.known;
        let found = files::read(&self.path).map_err(&error)?;
        if found.as_deref() == Some(ram) {
            return Ok(true);
        }
        if !ours(&found) {
            return Ok(false);
        }
        if let (true, Some(old)) = (self.misfit, &found) {
            self.back_up(old, turn)?;
        }
        let new = files::prepare(&self.path, ram, turn).map_err(&error)?;
        if !ours(&files::read(&self.path).map_err(&error)?) {
            return Ok(false);
        }
        new.finish().map_err(&error)?;
        Ok(true)
    }

    fn wrote(&mut self, ram: &[u8]) {
        self.known = Some(ram.to_vec());
        self.clean = ram.to_vec();
        self.misfit = false;
        self.written = true;
        self.left = false;
    }

    /// The usual file has something else in it. Leave it and stay in a copy.
    fn move_to_copy(&mut self, ram: &[u8], turn: &Guard) -> Result<SaveError, SaveError> {
        let file = self.path.clone();
        let copy = self.save_copy_in_turn(ram, turn)?;
        Ok(SaveError::Moved { file, copy })
    }

    /// Save to a new file and stay there. The last resort when the usual file
    /// cannot be written, so this does not depend on having the turn.
    pub fn save_copy(&mut self, ram: &[u8]) -> Result<PathBuf, SaveError> {
        let turn = files::lock(files::QUICK).unwrap_or(Guard::none());
        if let Some(replaced) = self.replaced.as_ref().map(|replaced| replaced.ram.clone()) {
            // Not `known`: something else can be in the file by now.
            let in_file = files::read(&self.path).is_ok_and(|found| found.as_ref() == Some(&replaced));
            if !in_file {
                // Not where this window saves from now on: if the next copy
                // fails, an autosave would write over this one.
                self.create_copy(&replaced, &turn)?;
            }
            self.replaced = None;
        }
        self.save_copy_in_turn(ram, &turn)
    }

    fn save_copy_in_turn(&mut self, ram: &[u8], turn: &Guard) -> Result<PathBuf, SaveError> {
        let copy = self.create_copy(ram, turn)?;
        self.path = copy.clone();
        self.wrote(ram);
        Ok(copy)
    }

    fn create_copy(&self, ram: &[u8], turn: &Guard) -> Result<PathBuf, SaveError> {
        let create = |game: &Path| {
            files::create((1..).map(|n| beside(game, &format!(" (copy {n}).sav"))), ram, turn)
                .map_err(failed(&beside(game, " (copy 1).sav")))
        };
        create(&self.rom).or_else(|e| match (&self.spare_folder, self.rom.file_name()) {
            (Some(folder), Some(name)) => create(&folder.join(name)),
            _ => Err(e),
        })
    }

    /// Make `imported` the game's save. Both the file it replaces and `ram`,
    /// the progress in this window, are kept. Returns the copy if the progress
    /// had to move to one.
    pub fn import(&mut self, ram: &[u8], imported: &[u8]) -> Result<Option<SaveError>, SaveError> {
        let turn = files::lock(files::PATIENT).map_err(SaveError::Failed)?;
        let moved = match self.leave_in_turn(ram, &turn) {
            Ok(()) => None,
            Err(e @ SaveError::Moved { .. }) => Some(e),
            Err(e) => return Err(e),
        };
        match (self.install(imported, &turn), moved) {
            (Ok(()), moved) => Ok(moved),
            (Err(e), None) => Err(e),
            // Without the import, the player still has to know about the copy.
            (Err(e), Some(moved)) => Err(SaveError::Failed(format!("{e}\n\n{moved}"))),
        }
    }

    /// The player chose this save for the game, so it goes where the game
    /// looks for it next time, even if this window had moved to a copy.
    fn install(&mut self, imported: &[u8], turn: &Guard) -> Result<(), SaveError> {
        let path = Self::path_for(&self.rom);
        let error = failed(&path);
        let mut kept = None;
        let mut keep_what_is_there = || {
            while let Some(old) = files::read(&path).map_err(&error)? {
                if old == imported || kept.as_ref() == Some(&old) {
                    break;
                }
                self.back_up(&old, turn)?;
                kept = Some(old);
            }
            Ok(())
        };
        keep_what_is_there()?;
        let new = files::prepare(&path, imported, turn).map_err(&error)?;
        keep_what_is_there()?;
        new.finish().map_err(&error)?;
        self.path = path.clone();
        self.wrote(imported);
        Ok(())
    }

    /// Keep the contents of the game's file as `.sav.bak`, or as `.sav.bak2`,
    /// `.sav.bak3`, ... if there are other backups already: each may be the
    /// only copy of something.
    fn back_up(&self, bytes: &[u8], turn: &Guard) -> Result<(), SaveError> {
        let name = |n: usize| match n {
            1 => beside(&self.rom, ".sav.bak"),
            _ => beside(&self.rom, &format!(".sav.bak{n}")),
        };
        for path in (1..).map(name) {
            match files::read(&path) {
                Ok(Some(old)) if old == bytes => return Ok(()),
                Ok(None) => break,
                _ => {}
            }
        }
        files::create((1..).map(name), bytes, turn).map_err(failed(&name(1)))?;
        Ok(())
    }

    /// A state was loaded over the progress `ram`. The next save keeps it.
    /// `brief`: it is only a short time of play away from another state.
    pub fn state_loaded(&mut self, ram: Vec<u8>, brief: bool) {
        // The start of a game that has never saved is no progress.
        let saved = self.known.is_some() && !self.misfit;
        // Between two saves only the first one counts: it was played the longest.
        if self.replaced.is_none() && (saved || ram != self.clean) {
            self.replaced = Some(Replaced { ram, brief });
        }
    }

    /// Write replaced progress to `Game.nes (replaced 1).sav`, moving older
    /// ones up to number 5.
    ///
    /// Many games keep changing their battery RAM while they run, so every
    /// retry from a state replaces a slightly different save. A few retries
    /// must not push out what was there before them: they share one file.
    fn keep_replaced(&mut self, ram: &[u8], turn: &Guard) -> Result<(), SaveError> {
        let Some(replaced) = self.replaced.take() else { return Ok(()) };
        if replaced.ram == ram {
            return Ok(());
        }
        let result = self.rotate(&replaced, turn).map_err(failed(&self.replaced_path(1)));
        if result.is_ok() {
            self.retry = replaced.brief.then_some(replaced.ram);
        } else {
            self.replaced = Some(replaced);
        }
        result
    }

    fn replaced_path(&self, number: usize) -> PathBuf {
        beside(&self.rom, &format!(" (replaced {number}).sav"))
    }

    fn rotate(&self, replaced: &Replaced, _turn: &Guard) -> io::Result<()> {
        let kept: Vec<_> = (1..=REPLACED).map(|n| files::read(&self.replaced_path(n))).collect();
        let holds = |n: usize, bytes: Option<&Vec<u8>>| kept[n - 1].as_ref().is_ok_and(|kept| kept.as_ref() == bytes);
        let retry = replaced.brief && self.retry.is_some() && holds(1, self.retry.as_ref());
        // The number to give up: the one with the same contents, the last
        // retry, a free one, or else the oldest.
        let last = (1..=REPLACED)
            .find(|&n| holds(n, Some(&replaced.ram)))
            .or(retry.then_some(1))
            .or((1..=REPLACED).find(|&n| holds(n, None)))
            .unwrap_or(REPLACED);
        // With the new one on the disk, only renaming is left to go wrong.
        let new = Temporary::write(files::folder(&self.rom), &replaced.ram)?;
        for n in (1..last).rev().filter(|&n| !holds(n, None)) {
            files::rename(&self.replaced_path(n), &self.replaced_path(n + 1))?;
        }
        new.rename(&self.replaced_path(1))
    }
}
