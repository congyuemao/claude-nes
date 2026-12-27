//! Files a command was asked to write. A report counts only if it was written
//! completely by this run: the previous one is removed before anything else
//! happens, the new one is written under a temporary name and renamed when it
//! is complete, and any failure on the way is an error.

use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

/// A report that is not written yet. Dropping it leaves no file behind.
pub struct Output {
    path: PathBuf,
    part: PathBuf,
}

impl Output {
    /// `wanted`: the names of all reports, none of which may be the temporary one.
    fn prepare(path: &Path, wanted: &[Option<&Path>]) -> Result<Output, String> {
        let part = (1..).find_map(|n: u32| {
            let mut part = path.as_os_str().to_owned();
            part.push(if n == 1 { ".part".into() } else { format!(".part{n}") });
            let part = PathBuf::from(part);
            if wanted.iter().flatten().any(|other| same(other, &part)) {
                return None;
            }
            match OpenOptions::new().write(true).create_new(true).open(&part) {
                Err(e) if e.kind() == ErrorKind::AlreadyExists => None,
                probe => Some(probe.map(|_| part)),
            }
        });
        // Even if the new report can't be written, the old one must not pass for it.
        let removed = match fs::remove_file(path) {
            Err(e) if path.exists() => Err(format!("{}: the old file can't be replaced: {e}", path.display())),
            _ => Ok(()),
        };
        let part = part.expect("some name is free").map_err(|e| format!("{}: can't be written: {e}", path.display()))?;
        let output = Output { path: path.to_path_buf(), part };
        removed.map(|()| output)
    }

    pub fn write(self, content: &[u8]) -> Result<(), String> {
        let written = OpenOptions::new().write(true).truncate(true).open(&self.part).and_then(|mut f| {
            f.write_all(content)?;
            f.sync_all()
        });
        written
            .and_then(|()| fs::rename(&self.part, &self.path))
            .map_err(|e| format!("{}: can't be written: {e}", self.path.display()))
    }

    /// Let `make` write the file itself, under the temporary name.
    pub fn write_with<T>(self, make: impl FnOnce(&Path) -> T) -> Result<T, String> {
        let result = make(&self.part);
        let complete = fs::metadata(&self.part).is_ok_and(|m| m.len() > 0);
        if complete {
            fs::rename(&self.part, &self.path)
                .map_err(|e| format!("{}: can't be written: {e}", self.path.display()))?;
        }
        Ok(result)
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        // Already gone after a successful write.
        let _ = fs::remove_file(&self.part);
    }
}

/// Whether two names stand for one file, there or not.
fn same(a: &Path, b: &Path) -> bool {
    if let (Ok(a), Ok(b)) = (a.canonicalize(), b.canonicalize()) {
        return a == b;
    }
    let key = |path: &Path| {
        let folder = path.parent().filter(|folder| !folder.as_os_str().is_empty()).unwrap_or(Path::new("."));
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        // Windows and macOS take upper and lower case for the same.
        let name = if cfg!(any(windows, target_os = "macos")) { name.to_lowercase() } else { name };
        (folder.canonicalize().unwrap_or(folder.to_path_buf()), name)
    };
    key(a) == key(b)
}

/// Get ready to write `wanted` (those that are `Some`), before the command
/// does its work. `inputs` are the files it reads, which no report may replace.
/// Nothing is touched if any of the names can't be right.
pub fn prepare<const N: usize>(wanted: [Option<&str>; N], inputs: &[impl AsRef<Path>]) -> Result<[Option<Output>; N], String> {
    let paths = wanted.map(|path| path.map(Path::new));
    let mut mistakes = Vec::new();
    for (i, path) in paths.iter().enumerate().filter_map(|(i, path)| Some((i, (*path)?))) {
        if inputs.iter().any(|input| same(path, input.as_ref())) {
            mistakes.push(format!("{}: this file is an input of the same command", path.display()));
        }
        if paths[..i].iter().flatten().any(|other| same(path, other)) {
            mistakes.push(format!("{}: two reports can't share one file", path.display()));
        }
    }
    if !mistakes.is_empty() {
        return Err(mistakes.join("\n"));
    }
    let outputs = paths.map(|path| Output::prepare(path?, &paths).map_err(|e| mistakes.push(e)).ok());
    if mistakes.is_empty() {
        Ok(outputs)
    } else {
        Err(mistakes.join("\n"))
    }
}

/// Write `content` to `output`, if that report was asked for.
pub fn write(output: Option<Output>, content: impl FnOnce() -> Vec<u8>) -> Result<(), String> {
    output.map_or(Ok(()), |o| o.write(&content()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: &[&Path] = &[];

    /// A fresh folder, removed when the test ends.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Folder {
            let dir = std::env::temp_dir().join(format!("nes-headless-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Folder(dir)
        }

        fn path(&self, name: &str) -> String {
            self.0.join(name).to_string_lossy().into_owned()
        }

        fn files(&self) -> Vec<String> {
            let mut names: Vec<String> =
                fs::read_dir(&self.0).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
            names.sort();
            names
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_report_replaces_the_old_one_and_leaves_nothing_else() {
        let dir = Folder::new("replace");
        let path = dir.path("a.json");
        fs::write(&path, "old").unwrap();
        let [output] = prepare([Some(&path)], NONE).unwrap();
        assert!(!Path::new(&path).exists(), "the old report is gone before the work starts");
        write(output, || b"new".to_vec()).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"new");
        assert_eq!(dir.files(), ["a.json"]);
    }

    #[test]
    fn a_run_that_never_writes_leaves_no_report() {
        let dir = Folder::new("abandoned");
        let path = dir.path("a.json");
        fs::write(&path, "old").unwrap();
        drop(prepare([Some(&path)], NONE).unwrap());
        assert!(dir.files().is_empty());
    }

    #[test]
    fn an_unwritable_report_is_an_error_and_the_others_do_not_go_stale() {
        let dir = Folder::new("unwritable");
        let old = dir.path("b.md");
        fs::write(&old, "old").unwrap();
        let missing = dir.path("nowhere/a.json");
        assert!(prepare([Some(&missing), Some(&old)], NONE).err().unwrap().contains("a.json"));
        assert!(dir.files().is_empty());
        // A folder of that name can't be replaced by a report either.
        fs::create_dir(dir.path("c.json")).unwrap();
        assert!(prepare([Some(&dir.path("c.json"))], NONE).is_err());
        assert_eq!(dir.files(), ["c.json"]);
    }

    #[test]
    fn a_report_never_replaces_an_input_or_another_report() {
        let dir = Folder::new("clash");
        let rom = dir.path("game.nes");
        fs::write(&rom, "rom").unwrap();
        assert!(prepare([Some(&rom)], &[Path::new(&rom)]).err().unwrap().contains("input"));
        assert_eq!(fs::read(&rom).unwrap(), b"rom");
        let twice = dir.path("out");
        assert!(prepare([Some(&twice), Some(&twice)], NONE).err().unwrap().contains("share"));
        assert_eq!(dir.files(), ["game.nes"]);
        // Whichever name comes first, a file that is there already stays as it is.
        fs::write(&twice, "old").unwrap();
        assert!(prepare([Some(&twice), Some(&rom)], &[Path::new(&rom)]).is_err());
        assert_eq!(dir.files(), ["game.nes", "out"]);
    }

    #[test]
    fn a_file_with_the_name_of_a_temporary_one_is_left_alone() {
        let dir = Folder::new("part");
        fs::write(dir.path("a.json.part"), "progress").unwrap();
        let (json, part) = (dir.path("a.json"), dir.path("b.part"));
        let [first, second] = prepare([Some(&json), Some(&part)], NONE).unwrap();
        write(first, || b"1".to_vec()).unwrap();
        write(second, || b"2".to_vec()).unwrap();
        assert_eq!(dir.files(), ["a.json", "a.json.part", "b.part"]);
        assert_eq!(fs::read(dir.path("a.json.part")).unwrap(), b"progress");
        let [one, other] = prepare([Some(&dir.path("x.part")), Some(&dir.path("x"))], NONE).unwrap();
        write(one, || b"1".to_vec()).unwrap();
        write(other, || b"2".to_vec()).unwrap();
        assert_eq!((fs::read(dir.path("x.part")).unwrap(), fs::read(dir.path("x")).unwrap()), (b"1".to_vec(), b"2".to_vec()));
    }
}
