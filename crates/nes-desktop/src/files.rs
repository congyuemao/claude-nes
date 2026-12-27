//! Writing next to a game so that neither a crash nor another window can
//! cost a file.
//!
//! New contents go to a temporary file in the same folder, which then takes
//! the final name: a file is the old one or the new one, never half of one.
//! Everything that looks at a file and then replaces it holds a [`Guard`], so
//! two windows take turns.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// How long to wait for another window. A turn lasts milliseconds, so this
/// only runs out if a player hangs in the middle of one.
pub const PATIENT: Duration = Duration::from_secs(3);
/// The same while a game is running and will try again soon anyway.
pub const QUICK: Duration = Duration::from_millis(250);

/// A turn at the save files. It ends when this is dropped, or with the process.
pub struct Guard(Option<File>);

/// Wait for a turn. All games share one lock: turns are short, and one file
/// can have several paths (links, network drives, upper and lower case), which
/// a lock per path would take for different files.
pub fn lock(wait: Duration) -> Result<Guard, String> {
    let path = lock_folder().join("claude-nes.lock");
    let file = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(&path);
    // Another user's lock file can be read, and that is enough to lock it.
    let Ok(file) = file.or_else(|_| File::open(&path)) else {
        // Never saving would be worse than the small chance of a collision.
        return Ok(Guard(None));
    };
    let start = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(Guard(Some(file))),
            Err(TryLockError::Error(_)) => return Ok(Guard(None)),
            Err(TryLockError::WouldBlock) if start.elapsed() < wait => {
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(TryLockError::WouldBlock) => {
                return Err("Another claude-nes window is busy saving. (另一个 claude-nes 窗口正在存档。)".into())
            }
        }
    }
}

impl Guard {
    /// For a last attempt after [`lock`] failed.
    pub fn none() -> Self {
        Self(None)
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        // Closing the file would do, but Windows promises no particular time.
        if let Some(file) = &self.0 {
            let _ = file.unlock();
        }
    }
}

/// The contents of `path`, or `None` if there is no such file.
pub fn read(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match read_save(path) {
        Ok(bytes) => Ok(Some(bytes)),
        // A name that is too long cannot exist either.
        Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::InvalidFilename) => Ok(None),
        Err(e) => Err(e),
    }
}

/// The contents of a save or state, which has to be an ordinary file: reading
/// a pipe would wait for somebody to write to it.
pub fn read_save(path: &Path) -> io::Result<Vec<u8>> {
    match fs::metadata(path) {
        Ok(what) if what.is_dir() => {
            Err(io::Error::new(ErrorKind::IsADirectory, "this is a folder, not a save file (这是文件夹，不是存档)"))
        }
        Ok(what) if !what.is_file() => {
            Err(io::Error::new(ErrorKind::InvalidInput, "this is not an ordinary file (这不是普通文件)"))
        }
        _ => patiently(|| fs::read(path), |code| matches!(code, 32 | 33)),
    }
}

/// `Game.nes` and `suffix` as one name, next to the game. The game's name is
/// cut if the result would be too long for a file system: only for files that
/// need not be found again by name.
pub fn beside(rom: &Path, suffix: &str) -> PathBuf {
    const LONGEST: usize = 255;
    let mut name = rom.file_name().unwrap_or_default().to_owned();
    if name.len() + suffix.len() > LONGEST {
        let text = name.to_string_lossy().into_owned();
        name = text[..text.floor_char_boundary(LONGEST - suffix.len())].into();
    }
    name.push(suffix);
    rom.with_file_name(name)
}

/// New contents for a file, complete and on the disk, but not in its place yet.
pub struct Prepared {
    new: Temporary,
    path: PathBuf,
}

/// Write `bytes` for the file `path`, whether or not it exists. That takes a
/// while, and not everybody waits for a turn: a sync tool, players up to
/// v0.4.0, another computer. So look at what is there after this, and then
/// [`finish`](Prepared::finish).
pub fn prepare(path: &Path, bytes: &[u8], _turn: &Guard) -> io::Result<Prepared> {
    // Write to where a link points instead of putting a file in its place.
    let is_link = fs::symlink_metadata(path).is_ok_and(|m| m.is_symlink());
    let target = if is_link { fs::canonicalize(path).ok() } else { None };
    let path = target.unwrap_or_else(|| path.to_owned());
    Ok(Prepared { new: Temporary::write(folder(&path), bytes)?, path })
}

impl Prepared {
    /// If this fails, the file is as before.
    pub fn finish(self) -> io::Result<()> {
        self.new.rename(&self.path)
    }
}

/// Put `bytes` in the file `path`, which this player made up itself. If a link
/// has that name, what it points to is somebody else's: only the link goes.
pub fn replace_own(path: &Path, bytes: &[u8], _turn: &Guard) -> io::Result<()> {
    Temporary::write(folder(path), bytes)?.rename(path)
}

/// Put `bytes` in the first of `names` that is free and return that name. All
/// names are in one folder. Never replaces a file.
pub fn create(names: impl Iterator<Item = PathBuf>, bytes: &[u8], _turn: &Guard) -> io::Result<PathBuf> {
    let mut temporary = None;
    for path in names {
        if temporary.is_none() {
            temporary = Some(Temporary::write(folder(&path), bytes)?);
        }
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(_) => {}
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
        // The empty file reserves the name, so this replaces nothing else.
        let result = temporary.unwrap().rename(&path);
        if result.is_err() {
            let _ = fs::remove_file(&path);
        }
        return result.map(|()| path);
    }
    Err(ErrorKind::AlreadyExists.into())
}

pub fn rename(from: &Path, to: &Path) -> io::Result<()> {
    step(Step::Rename)?;
    let in_the_way = || fs::metadata(to).is_ok_and(|m| m.is_dir() || m.permissions().readonly());
    patiently(|| fs::rename(from, to), |code| matches!(code, 32 | 33) || code == 5 && !in_the_way())
}

/// On Windows a virus scanner or a sync tool may hold a file for a moment.
/// `held` tells its error codes from those that will not go away.
fn patiently<T>(attempt: impl Fn() -> io::Result<T>, held: impl Fn(i32) -> bool) -> io::Result<T> {
    for _ in 0..10 {
        match attempt() {
            Err(e) if cfg!(windows) && e.raw_os_error().is_some_and(&held) => {
                step(Step::Busy)?;
                std::thread::sleep(Duration::from_millis(20));
            }
            result => return result,
        }
    }
    attempt()
}

/// Have the contents on the disk before the file gets its name.
fn sync(file: &File) -> io::Result<()> {
    match file.sync_all() {
        // macOS asks the disk itself to finish, which network shares refuse
        // (ENOTSUP). The usual way has to do there.
        #[cfg(target_vendor = "apple")]
        Err(e) if e.raw_os_error() == Some(45) => {
            use std::os::fd::AsRawFd;
            extern "C" {
                fn fsync(file: i32) -> i32;
            }
            // SAFETY: the descriptor is open as long as `file` is.
            match unsafe { fsync(file.as_raw_fd()) } {
                0 => Ok(()),
                _ => Err(io::Error::last_os_error()),
            }
        }
        result => result,
    }
}

/// Delete the temporary files of players that ended in the middle of writing.
/// A running player has its file locked, or has the turn.
pub fn remove_leftovers(folder: &Path, turn: &Guard) {
    if turn.0.is_none() {
        return;
    }
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        if !entry.file_name().to_str().is_some_and(is_temporary_name) {
            continue;
        }
        let path = entry.path();
        let file = OpenOptions::new().read(true).write(true).open(&path);
        if file.is_ok_and(|file| file.try_lock().is_ok()) {
            let _ = fs::remove_file(path);
        }
    }
}

/// The folder of a file. `Path::parent` calls the current one "".
pub fn folder(path: &Path) -> &Path {
    path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."))
}

/// `claude-nes-<process>-<number>.tmp`: short, so it fits wherever the game's
/// name does.
fn temporary_name(number: u32) -> String {
    format!("claude-nes-{}-{number}.tmp", std::process::id())
}

fn is_temporary_name(name: &str) -> bool {
    let middle = name.strip_prefix("claude-nes-").and_then(|n| n.strip_suffix(".tmp"));
    let is_number = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    middle.and_then(|m| m.split_once('-')).is_some_and(|(process, number)| is_number(process) && is_number(number))
}

/// A complete file that has no name of its own yet. Deleted unless renamed.
pub struct Temporary(PathBuf);

impl Temporary {
    pub fn write(folder: &Path, bytes: &[u8]) -> io::Result<Self> {
        let mut number = 0;
        // An earlier process with the same id may have left files behind.
        let (temporary, mut file) = loop {
            let path = folder.join(temporary_name(number));
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(file) => break (Self(path), file),
                Err(e) if e.kind() == ErrorKind::AlreadyExists => number += 1,
                Err(e) => return Err(e),
            }
        };
        // Tells `remove_leftovers` that somebody is still using it.
        let _ = file.try_lock();
        file.write_all(bytes)?;
        step(Step::Written(&file))?;
        sync(&file)?;
        Ok(temporary)
    }

    pub fn rename(self, to: &Path) -> io::Result<()> {
        rename(&self.0, to)?;
        std::mem::forget(self);
        Ok(())
    }
}

impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// The places where the tests let something go wrong.
#[cfg_attr(not(test), allow(dead_code))]
pub enum Step<'a> {
    Written(&'a File),
    Rename,
    /// Another program holds the file. The next try is in a moment.
    Busy,
}

#[cfg(not(test))]
fn step(_: Step) -> io::Result<()> {
    Ok(())
}

#[cfg(not(test))]
use std::env::temp_dir as lock_folder;

#[cfg(test)]
pub use faults::{lock_folder, set_lock_folder, step, with_faults};

#[cfg(test)]
mod faults {
    use super::Step;
    use std::cell::RefCell;
    use std::io;
    use std::path::PathBuf;

    type Fault = Box<dyn FnMut(Step) -> io::Result<()>>;

    thread_local! {
        static FAULT: RefCell<Option<Fault>> = const { RefCell::new(None) };
        static LOCK_FOLDER: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
    }

    /// Tests that run at the same time must not wait for each other.
    pub fn set_lock_folder(folder: PathBuf) {
        LOCK_FOLDER.set(Some(folder));
    }

    pub fn lock_folder() -> PathBuf {
        LOCK_FOLDER.with_borrow(Clone::clone).unwrap_or_else(std::env::temp_dir)
    }

    pub fn step(step: Step) -> io::Result<()> {
        FAULT.with_borrow_mut(|fault| fault.as_mut().map_or(Ok(()), |fault| fault(step)))
    }

    /// Run `body` with `fault` deciding at every step whether it fails.
    pub fn with_faults<T>(fault: impl FnMut(Step) -> io::Result<()> + 'static, body: impl FnOnce() -> T) -> T {
        FAULT.set(Some(Box::new(fault)));
        let result = body();
        FAULT.set(None);
        result
    }
}
