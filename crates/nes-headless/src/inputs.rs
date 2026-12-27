//! The files the tests are run on. A result is only comparable with an
//! earlier one if the ROMs and reference files are the same, so their
//! SHA-256 values are kept in `tests/inputs.sha256` (the format of the
//! `sha256sum` program, paths relative to that file).

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};

use crate::list::{self, Category, Evidence, SuiteEntry};
use crate::suite::{file_name, file_sha256, Counts};

struct Recorded {
    /// Hash and path of each file.
    files: Vec<(String, String)>,
    /// The test lists whose files all have to be recorded ("# lists: ...").
    lists: Vec<String>,
}

fn read(text: &str) -> Result<Recorded, Vec<String>> {
    let mut recorded = Recorded { files: Vec::new(), lists: Vec::new() };
    let mut mistakes = Vec::new();
    for (n, line) in text.lines().enumerate().map(|(i, line)| (i + 1, line.trim_end())) {
        if let Some(comment) = line.strip_prefix('#') {
            if let Some(lists) = comment.trim().strip_prefix("lists:") {
                recorded.lists.extend(lists.split_whitespace().map(String::from));
            }
            continue;
        }
        if line.is_empty() {
            continue;
        }
        // "<hash>  <path>", or "<hash> *<path>" from sha256sum on Windows.
        let parts = line.split_once(' ').map(|(hash, path)| (hash, path.trim_start_matches([' ', '*'])));
        match parts {
            Some((hash, path))
                if hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()) && !path.is_empty() =>
            {
                if recorded.files.iter().any(|(_, other)| other == path) {
                    mistakes.push(format!("{n}: {path} is listed twice"));
                }
                recorded.files.push((hash.to_ascii_lowercase(), path.into()));
            }
            _ => mistakes.push(format!("{n}: not a SHA-256 and a path: \"{line}\"")),
        }
    }
    if recorded.files.is_empty() {
        mistakes.push("0: no file is recorded".into());
    }
    if recorded.lists.is_empty() {
        mistakes.push("0: the line \"# lists: ...\" is missing".into());
    }
    if mistakes.is_empty() {
        Ok(recorded)
    } else {
        Err(mistakes)
    }
}

/// `inputs <inputs.sha256>`: every recorded file is there and unchanged, and
/// every file the lists use is recorded.
pub fn check(path: &Path) -> Result<(), String> {
    let base = path.parent().unwrap_or(Path::new("."));
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let recorded = read(&text).map_err(|mistakes| {
        let lines: Vec<String> =
            mistakes.iter().map(|m| format!("{}:{}", path.display(), m.trim_start_matches("0:"))).collect();
        lines.join("\n")
    })?;
    let mut problems = Vec::new();
    let mut known: HashSet<PathBuf> = HashSet::new();
    let mut missing = 0;
    for (want, name) in &recorded.files {
        let file = base.join(name);
        match std::fs::read(&file) {
            Ok(data) => {
                let got = crate::sha256::hex(&data);
                if got != *want {
                    problems.push(format!("{name}: different file (SHA-256 {got}, recorded {want})"));
                }
                known.insert(file.canonicalize().unwrap_or(file));
            }
            Err(e) => {
                missing += 1;
                problems.push(format!("{name}: missing ({e})"));
                known.insert(file);
            }
        }
    }
    for name in &recorded.lists {
        for entry in list::parse(&base.join(name))? {
            for file in entry.files() {
                if !known.contains(file) && !file.canonicalize().is_ok_and(|f| known.contains(&f)) {
                    problems.push(format!("{}: used in {name}:{}, but not recorded", file.display(), entry.line));
                }
            }
        }
    }
    if problems.is_empty() {
        println!("all {} test inputs are the recorded ones", recorded.files.len());
        return Ok(());
    }
    // Without the test ROMs this would be one line for each of them.
    const SHOWN: usize = 20;
    if problems.len() > SHOWN {
        let more = problems.len() - SHOWN;
        problems.truncate(SHOWN);
        problems.push(format!("... and {more} more"));
    }
    if missing > 0 {
        problems.push(format!("{missing} files are missing; scripts/fetch-test-roms.sh downloads the test ROMs"));
    }
    Err(problems.join("\n"))
}

/// `inventory <list>...`: what the lists consist of, one by one and together,
/// as Markdown. Nothing is run.
pub fn inventory(lists: &[&str]) -> Result<(), String> {
    let mut parsed: Vec<(String, Vec<SuiteEntry>)> = Vec::new();
    for path in lists.iter().map(Path::new) {
        parsed.push((file_name(path), list::parse(path)?));
    }
    let mut hashes: BTreeMap<PathBuf, String> = BTreeMap::new();
    let mut missing = BTreeSet::new();
    for entry in parsed.iter().flat_map(|(_, entries)| entries) {
        match file_sha256(&entry.path) {
            Some(hash) => _ = hashes.insert(entry.path.clone(), hash),
            None => _ = missing.insert(entry.path.display().to_string()),
        }
    }
    if !missing.is_empty() {
        let names: Vec<String> = missing.into_iter().map(|name| format!("{name}: can't be read")).collect();
        return Err(names.join("\n"));
    }
    println!("| List | Scenarios | Scored | ROM files | Different ROMs |\n|---|---|---|---|---|");
    let row = |name: &str, entries: &[&SuiteEntry]| {
        let mut counts = Counts::default();
        entries.iter().for_each(|e| counts.add(e, hashes.get(&e.path).map(String::as_str)));
        let scored = entries.iter().filter(|e| e.category == Category::Scored).count();
        println!("| {name} | {} | {scored} | {} | {} |", counts.scenarios, counts.files.len(), counts.contents.len());
    };
    for (name, entries) in &parsed {
        row(name, &entries.iter().collect::<Vec<_>>());
    }
    let all: Vec<&SuiteEntry> = parsed.iter().flat_map(|(_, entries)| entries).collect();
    if parsed.len() > 1 {
        row("together", &all);
    }

    // Each different ROM with every kind of evidence it is scored by.
    let mut kinds: BTreeMap<&str, BTreeSet<Evidence>> = BTreeMap::new();
    for entry in &all {
        let of_rom = kinds.entry(&hashes[&entry.path]).or_default();
        if entry.category == Category::Scored {
            of_rom.insert(entry.grader.evidence());
        }
    }
    println!("\n| Different ROMs | |\n|---|---|");
    for kind in Evidence::ALL {
        let count = kinds.values().filter(|k| k.len() == 1 && k.contains(&kind)).count();
        println!("| {count} | {} |", kind.describe());
    }
    println!("| {} | more than one of these |", kinds.values().filter(|k| k.len() > 1).count());
    println!("| {} | observed, never scored |", kinds.values().filter(|k| k.is_empty()).count());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

    #[test]
    fn reads_both_sha256sum_forms() {
        let text = format!("# made with sha256sum\n# lists: a.txt b.txt\n{HASH}  ../x y.nes\n{} *z.nes\n", HASH.to_uppercase());
        let got = read(&text).ok().unwrap();
        assert_eq!(got.lists, ["a.txt", "b.txt"]);
        assert_eq!(got.files, [(HASH.to_string(), "../x y.nes".to_string()), (HASH.into(), "z.nes".into())]);
    }

    #[test]
    fn garbled_or_empty_records_are_mistakes() {
        let line = format!("{HASH}  a.nes\n");
        for (text, hint) in [
            (String::new(), "no file"),
            (line.clone(), "\"# lists: ...\" is missing"),
            ("# lists: a\n".into(), "no file"),
            (format!("# lists: a\n{line}{line}"), "listed twice"),
            (format!("# lists: a\n{line}{}  b.nes\n", &HASH[1..]), "3: not a SHA-256"),
            (format!("# lists: a\n{line}{HASH}\n"), "3: not a SHA-256"),
            (format!("# lists: a\n{line}{HASH}  \n"), "3: not a SHA-256"),
        ] {
            let e = read(&text).err().unwrap_or_else(|| panic!("{text}"));
            assert!(e.iter().any(|m| m.contains(hint)), "{hint}: {e:?}");
        }
    }

    /// Files the lists don't mention, but the other checks in CI read.
    #[test]
    fn the_real_record_covers_the_other_checks() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/inputs.sha256");
        let recorded = read(&std::fs::read_to_string(path).unwrap()).ok().unwrap();
        assert_eq!(recorded.lists, ["suite.txt", "tasvideos.txt", "games.txt"]);
        for name in [
            "../test-roms/ntr/other/nestest.nes",
            "../test-roms/ntr/other/nestest.log",
            "../test-roms/accuracycoin/AccuracyCoin.nes",
            "../test-roms/ntr/volume_tests/recordings/nes-001.ogg",
        ] {
            assert!(recorded.files.iter().any(|(_, file)| file == name), "{name}");
        }
    }

    /// Losing a line of a list would go unnoticed: everything counts what is
    /// left. So a change to a list is only complete with its new hash.
    #[test]
    fn the_lists_themselves_are_recorded() {
        let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests");
        let recorded = read(&std::fs::read_to_string(tests.join("inputs.sha256")).unwrap()).ok().unwrap();
        for name in recorded.lists.iter().map(String::as_str).chain(["accuracycoin_tests.tsv", "volume_reference_nes001.txt"]) {
            let hash = file_sha256(&tests.join(name)).unwrap();
            assert!(recorded.files.contains(&(hash.clone(), name.into())), "{name} is now {hash}");
        }
    }
}
