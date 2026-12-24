//! Files a command was asked to write. A report counts only if it was written
//! completely by this run: the previous one is removed before anything else
//! happens, the new one is written under a temporary name and renamed when it
//! is complete, and any failure on the way is an error.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

/// A report that is not written yet. Dropping it leaves no file behind.
pub struct Output {
    path: PathBuf,
    part: PathBuf,
}

impl Output {
    fn prepare(path: &Path) -> Result<Output, String> {
        let mut part = path.as_os_str().to_owned();
        part.push(".part");
        let part = PathBuf::from(part);
        let probe = File::create(&part);
        // Even if the new report can't be written, the old one must not pass for it.
        let removed = match fs::remove_file(path) {
            Err(e) if path.exists() => Err(format!("{}: the old file can't be replaced: {e}", path.display())),
            _ => Ok(()),
        };
        probe.map_err(|e| format!("{}: can't be written: {e}", path.display()))?;
        let output = Output { path: path.to_path_buf(), part };
        removed.map(|()| output)
    }

    pub fn write(self, content: &[u8]) -> Result<(), String> {
        let written = File::create(&self.part).and_then(|mut f| {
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

/// Get ready to write `wanted` (those that are `Some`), before the command
/// does its work. `inputs` are the files it reads, which no report may replace.
pub fn prepare<const N: usize>(wanted: [Option<&str>; N], inputs: &[&Path]) -> Result<[Option<Output>; N], String> {
    let same = |a: &Path, b: &Path| matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b);
    let paths = wanted.map(|path| path.map(Path::new));
    if let Some(clash) = paths.iter().flatten().find(|path| inputs.iter().any(|input| same(path, input))) {
        return Err(format!("{}: this file is an input of the same command", clash.display()));
    }
    let mut mistakes = Vec::new();
    let mut taken: Vec<PathBuf> = Vec::new();
    let outputs = paths.map(|path| {
        let output = Output::prepare(path?).map_err(|e| mistakes.push(e)).ok()?;
        if taken.iter().any(|other| same(other, &output.part)) {
            mistakes.push(format!("{}: two reports can't share one file", output.path.display()));
        }
        taken.push(output.part.clone());
        Some(output)
    });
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
        let [output] = prepare([Some(&path)], &[]).unwrap();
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
        drop(prepare([Some(&path)], &[]).unwrap());
        assert!(dir.files().is_empty());
    }

    #[test]
    fn an_unwritable_report_is_an_error_and_the_others_do_not_go_stale() {
        let dir = Folder::new("unwritable");
        let old = dir.path("b.md");
        fs::write(&old, "old").unwrap();
        let missing = dir.path("nowhere/a.json");
        assert!(prepare([Some(&missing), Some(&old)], &[]).err().unwrap().contains("a.json"));
        assert!(dir.files().is_empty());
        // A folder of that name can't be replaced by a report either.
        fs::create_dir(dir.path("c.json")).unwrap();
        assert!(prepare([Some(&dir.path("c.json"))], &[]).is_err());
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
        assert!(prepare([Some(&twice), Some(&twice)], &[]).err().unwrap().contains("share"));
        assert_eq!(dir.files(), ["game.nes"]);
    }
}
