//! Runs the real program in a temporary folder: exit codes, messages and the
//! files it leaves behind. The ROMs are Star Basket and tiny programs
//! assembled here, so nothing has to be downloaded.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[path = "../src/sha256.rs"]
mod sha256;

/// Star Basket's title screen after 60 frames.
const TITLE: &str = "star.nes 60 crc=3BD430E6";

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let dir = std::env::temp_dir().join(format!("nes-headless-cli-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let game = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../games/star-basket/star-basket.nes");
        fs::copy(game, dir.join("star.nes")).unwrap();
        Folder(dir)
    }

    fn write(&self, name: &str, content: impl AsRef<[u8]>) {
        fs::write(self.0.join(name), content).unwrap();
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.0.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    fn has(&self, name: &str) -> bool {
        self.0.join(name).exists()
    }

    /// Run the program here; its exit code and everything it printed.
    fn run(&self, args: &[&str]) -> (i32, String) {
        let out = Command::new(env!("CARGO_BIN_EXE_nes-headless")).args(args).current_dir(&self.0).output().unwrap();
        let text = String::from_utf8_lossy(&out.stdout) + String::from_utf8_lossy(&out.stderr);
        assert!(!text.contains("panicked"), "{args:?}: {text}");
        (out.status.code().expect("an exit code"), text.into_owned())
    }

    /// Run a list with these lines and compare the exit code.
    fn list(&self, lines: &str, options: &[&str], want: i32) -> String {
        self.write("list.txt", lines);
        let (code, text) = self.run(&[&["suite", "list.txt"], options].concat());
        assert_eq!(code, want, "{lines}\n{options:?}\n{text}");
        text
    }

    /// The status a ROM gets as a scored test with these frames and tags.
    fn status(&self, rom: &str, rest: &str) -> String {
        self.write("list.txt", format!("{rom} {rest}\n"));
        let (code, text) = self.run(&["suite", "list.txt", "--json", "status.json"]);
        let json = self.read("status.json");
        let status = field(&json, "status");
        assert_eq!(code, i32::from(status != "PASS"), "{rom} {rest}: {text}");
        status
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The first value of a string field in a JSON report.
fn field(json: &str, name: &str) -> String {
    let start = json.find(&format!("\"{name}\": \"")).unwrap_or_else(|| panic!("no {name} in {json}")) + name.len() + 5;
    json[start..].split('"').next().unwrap().to_string()
}

/// A 16 KiB cartridge without a mapper that runs `code` at $C000.
fn cartridge(code: &[u8]) -> Vec<u8> {
    let mut rom = b"NES\x1a\x01\x01\0\0\0\0\0\0\0\0\0\0".to_vec();
    let mut prg = vec![0xEA; 0x4000];
    prg[..code.len()].copy_from_slice(code);
    prg[0x3FFA..].copy_from_slice(&[0x00, 0xC0, 0x00, 0xC0, 0x00, 0xC0]);
    rom.extend(prg);
    rom.extend([0; 0x2000]);
    rom
}

/// Stops the processor for good (an opcode that locks it up), or stays in place.
const JAM: [u8; 1] = [0x02];
const STAY: [u8; 2] = [0xD0, 0xFE]; // BNE to itself, after a load that isn't 0

fn wait_for_frames(n: u8) -> Vec<u8> {
    // BIT $2002; BPL back
    [0x2C, 0x02, 0x20, 0x10, 0xFB].repeat(n.into())
}

/// LDA #value; STA address
fn store(address: u16, value: u8) -> Vec<u8> {
    vec![0xA9, value, 0x8D, address as u8, (address >> 8) as u8]
}

/// Prints `lines` on screen like blargg's older tests, then runs `end`.
fn printing(lines: &[&str], end: &[u8]) -> Vec<u8> {
    let mut code = wait_for_frames(3);
    for (row, line) in lines.iter().enumerate() {
        let at = 0x2042 + 32 * row as u16;
        code.extend(store(0x2006, (at >> 8) as u8));
        code.extend(store(0x2006, at as u8));
        for ch in line.bytes() {
            code.extend(store(0x2007, ch));
        }
    }
    code.extend([0xA9, 1]);
    code.extend(end);
    cartridge(&code)
}

/// Reports `result` and `text` the way blargg's newer tests do, then runs `end`.
fn reporting(result: u8, text: &str, end: &[u8]) -> Vec<u8> {
    let mut code = store(0x6000, 0x80);
    for (i, byte) in [0xDE, 0xB0, 0x61].into_iter().enumerate() {
        code.extend(store(0x6001 + i as u16, byte));
    }
    code.extend(wait_for_frames(3));
    for (i, ch) in text.bytes().chain([0]).enumerate() {
        code.extend(store(0x6004 + i as u16, ch));
    }
    code.extend(store(0x6000, result));
    code.extend([0xA9, 1]);
    code.extend(end);
    cartridge(&code)
}

#[test]
fn a_good_list_passes_and_its_reports_say_what_was_run() {
    let dir = Folder::new("good");
    dir.write("a.json", "old");
    let lines = format!("# Title | screen\n{TITLE}\nstar.nes 120 crc=60:3BD430E6,90:451F1C4B,120:35C2E27C input=60=T;62=\n");
    // With Start pressed the picture after 90 frames is another one, whatever the last frame is.
    let text = dir.list(&lines, &["--json", "a.json", "--md", "a.md"], 1);
    assert!(text.contains("1/2 scored tests passed") && text.contains("list.txt: FAILED"), "{text}");
    assert!(dir.read("a.json").contains("\"verdict\": \"FAILED\"") && dir.read("a.md").contains("**FAILED**"));

    let lines = format!("# Title | screen\n{TITLE}\nstar.nes 90 crc=60:3BD430E6,90:451F1C4B\n");
    let text = dir.list(&lines, &["--json", "a.json", "--md", "a.md"], 0);
    assert!(text.contains("2 scenarios, 1 ROM files, 1 different ROMs") && text.contains("list.txt: PASSED"), "{text}");
    let json = dir.read("a.json");
    let hash = sha256::hex(&fs::read(dir.0.join("star.nes")).unwrap());
    for part in [
        "\"version\": \"0.",
        "\"list\": \"list.txt\"",
        "\"verdict\": \"PASSED\"",
        "\"passed\": 2,\n  \"scored\": 2,\n  \"total_roms\": 2",
        "\"line\": 2, \"group\": \"Title | screen\", \"category\": \"scored\", \"rom\": \"star.nes\"",
        "\"grader\": \"crc\", \"evidence\": \"recorded\", \"status\": \"PASS\", \"passed\": true, \"frames\": 60",
        "90: frame crc 451F1C4B, expected 451F1C4B",
        &hash,
    ] {
        assert!(json.contains(part), "{part} in {json}");
    }
    let md = dir.read("a.md");
    assert!(md.contains("**PASSED**") && md.contains("## Title \\| screen") && md.contains("| `star.nes` | crc | PASS |"), "{md}");
    assert!(!dir.has("a.json.part") && !dir.has("a.md.part"));
}

#[test]
fn a_bad_list_is_not_run_and_leaves_no_report() {
    let dir = Folder::new("bad");
    for (lines, hints) in [
        ("absent.nes 10 accept=\n", vec!["list.txt:1: \"accept=\""]),
        ("absent.nes 10 accept=ABCD,\n", vec!["empty"]),
        ("star.nes 60 crc=3BD430E6 mixre\n", vec!["list.txt:1: \"mixre\": unknown tag"]),
        ("star.nes 60 crc=3BD430E6 pal\n", vec!["\"pal\": has no effect"]),
        ("star.nes 0 info\n", vec!["\"0\": not a number of frames"]),
        ("", vec!["no test in this list"]),
        ("star.nes 60\n\nstar.nes x\nstar.nes 5 crc=1 input=9=Q;9=A\n", vec!["list.txt:3:", "list.txt:4: \"crc=1\"", "'Q'"]),
    ] {
        dir.write("a.json", "{\"passed\": 1}");
        dir.write("a.md", "all fine");
        let text = dir.list(lines, &["--json", "a.json", "--md", "a.md"], 1);
        assert!(hints.iter().all(|h| text.contains(h)), "{lines}: {text}");
        assert!(!text.contains("scored tests passed"), "it was run: {text}");
        assert!(!dir.has("a.json") && !dir.has("a.md") && !dir.has("a.json.part"), "{lines}");
    }
    let (code, text) = dir.run(&["suite", "nowhere.txt"]);
    assert!(code == 1 && text.contains("nowhere.txt"), "{text}");
}

#[test]
fn a_run_must_score_something() {
    let dir = Folder::new("unscored");
    let info = format!("{TITLE} info\n");
    assert!(dir.list(&info, &[], 1).contains("no scored tests"));
    assert!(dir.list(&format!("{TITLE} exclusive\n"), &[], 1).contains("no scored tests"));
    assert!(dir.list(&format!("{TITLE}\n"), &["--filter", "never"], 1).contains("no test matches the filter"));
    let text = dir.list(&info, &["--observe", "--json", "a.json", "--md", "a.md"], 0);
    assert!(text.contains("NO SCORED TESTS") && !text.contains("PASSED"), "{text}");
    assert!(dir.read("a.json").contains("\"verdict\": \"NO SCORED TESTS\"") && dir.read("a.md").contains("**NO SCORED TESTS**"));
    assert!(dir.list(&format!("{TITLE}\n"), &["--observe", "--filter", "never"], 1).contains("no test matches"));
    // A filter is part of the report.
    let both = format!("{TITLE}\nabsent.nes 5\n");
    dir.list(&both, &["--filter", "star", "--json", "a.json"], 0);
    assert!(dir.read("a.json").contains("\"filter\": \"star\""));
}

#[test]
fn an_informational_rom_that_did_not_run_fails_the_list() {
    let dir = Folder::new("info");
    dir.write("jam.nes", cartridge(&JAM));
    dir.write("done.nes", reporting(0, "Listen for yourself", &STAY));
    assert!(dir.list(&format!("{TITLE}\nmissing.nes 5 info\n"), &[], 1).contains("missing.nes: ERROR"));
    dir.list(&format!("{TITLE}\njam.nes 60 info\n"), &[], 1);
    dir.list(&format!("{TITLE}\njam.nes 60 exclusive\n"), &[], 1);
    dir.write("garbage.nes", "not a ROM");
    dir.list(&format!("{TITLE}\ngarbage.nes 60 info\n"), &[], 1);
    // Not reaching a verdict is what makes a ROM informational.
    dir.list(&format!("{TITLE}\ndone.nes 100 info\n"), &[], 0);
}

#[test]
fn screens_pass_only_with_a_complete_verdict() {
    let dir = Folder::new("screen");
    let passes = |lines: &[&str]| {
        dir.write("t.nes", printing(lines, &STAY));
        dir.status("t.nes", "200")
    };
    assert_eq!(passes(&["SPRITE HIT", " PASSED"]), "PASS");
    assert_eq!(passes(&["$01"]), "PASS");
    assert_eq!(passes(&["$03"]), "FAIL(3)");
    assert_eq!(passes(&["NOT PASSED"]), "FAIL(1)");
    assert_eq!(passes(&["ERROR", "PASSED"]), "FAIL(1)");
    assert_eq!(passes(&["Failed #7"]), "FAIL(7)");
    assert_eq!(passes(&["BYPASS"]), "TIMEOUT");
    assert_eq!(passes(&["PRESS A TO PASS"]), "TIMEOUT");
    assert_eq!(passes(&["Test 1", "Passed", "Test 2"]), "TIMEOUT");
}

#[test]
fn a_program_that_reports_no_verdict_does_not_pass() {
    let dir = Folder::new("reports");
    let status = |result, text| {
        dir.write("t.nes", reporting(result, text, &STAY));
        dir.status("t.nes", "200")
    };
    assert_eq!(status(0, "01-basics\n\nPassed\n"), "PASS");
    assert_eq!(status(0, "All 4 tests passed\n"), "PASS");
    assert_eq!(status(0, "3. Should play short tone."), "UNDECIDED");
    assert_eq!(status(0, "x\n\nDone\n"), "UNDECIDED");
    assert_eq!(status(5, "Passed\n"), "FAIL(5)");
}

#[test]
fn a_locked_up_console_never_passes() {
    let dir = Folder::new("jam");
    let later = [wait_for_frames(4), JAM.to_vec()].concat();
    dir.write("report.nes", reporting(0, "Passed\n", &JAM));
    assert_eq!(dir.status("report.nes", "200"), "JAMMED");
    dir.write("report-later.nes", reporting(0, "Passed\n", &later));
    assert_eq!(dir.status("report-later.nes", "200"), "JAMMED");
    dir.write("screen.nes", printing(&["PASSED"], &later));
    assert_eq!(dir.status("screen.nes", "200"), "JAMMED");
    assert_eq!(dir.status("screen.nes", "200 accept=PASSED"), "JAMMED");
    // Even the picture it stopped with is right.
    dir.status("screen.nes", "60 crc=00000000");
    let shown = dir.read("status.json").split("frame crc ").nth(1).unwrap()[..8].to_string();
    assert_eq!(dir.status("screen.nes", &format!("60 crc={shown}")), "JAMMED");
    // Nor by its sound: an empty reference file would only fail for another reason.
    dir.write("levels.txt", "1.0\n".repeat(36));
    assert_eq!(dir.status("screen.nes", "60 mixer"), "JAMMED");
    assert_eq!(dir.status("screen.nes", "60 volume=levels.txt"), "JAMMED");
    dir.write("M0_x.nes", printing(&["000", "x : 0000"], &later));
    assert_eq!(dir.status("M0_x.nes", "200 holy"), "JAMMED");
    dir.write("M0_x.nes", printing(&["000", "x : 0000"], &STAY));
    assert_eq!(dir.status("M0_x.nes", "200 holy"), "PASS");
}

#[test]
fn sound_measurements_know_their_programs() {
    // Star Basket is loud, quiet and loud again, which is all that the mixer test listens for.
    let dir = Folder::new("sound");
    for tag in ["mixer", "noise", "dmc=latency"] {
        let status = dir.status("star.nes", &format!("600 {tag}"));
        assert!(status.starts_with("ERROR(") && status.contains("input CRC"), "{tag}: {status}");
    }
}

#[test]
fn accepted_results_are_whole_words_of_a_rom_that_did_not_fail() {
    let dir = Folder::new("accept");
    dir.write("sum.nes", printing(&["11 22", "159A7A8F"], &STAY));
    assert_eq!(dir.status("sum.nes", "100 accept=5E3DF9C4,159A7A8F"), "PASS");
    assert_eq!(dir.status("sum.nes", "100 accept=159a7a8f"), "PASS");
    assert_eq!(dir.status("sum.nes", "100 accept=159A7A8"), "FAIL(1)");
    assert_eq!(dir.status("sum.nes", "100 accept=A"), "FAIL(1)");
    dir.write("bad.nes", printing(&["159A7A8F", "Failed #2"], &STAY));
    assert_eq!(dir.status("bad.nes", "100 accept=159A7A8F"), "FAIL(2)");
    assert!(dir.status("missing.nes", "100 accept=ERROR").starts_with("ERROR("));
}

#[test]
fn reports_that_cannot_be_written_fail_the_command() {
    let dir = Folder::new("unwritable");
    let list = format!("{TITLE}\n");
    for option in ["--json", "--md"] {
        assert!(dir.list(&list, &[option, "nowhere/report"], 1).contains("can't be written"));
    }
    assert!(dir.list(&list, &["--json", "x", "--md", "x"], 1).contains("share"));
    assert!(dir.list(&list, &["--json", "list.txt"], 1).contains("input"));
    assert_eq!(dir.read("list.txt"), list);
    for args in [
        &["run", "star.nes", "--frames", "5", "--png", "nowhere/a.png"][..],
        &["shot", "star.nes", "5", "nowhere/a.png"],
        &["shot", "star.nes", "5", "nowhere/a.png", "--every", "2"],
        &["shot", "star.nes", "5", "star.nes"],
        &["audio", "star.nes", "5", "--wav", "nowhere/a.wav"],
        &["scan", ".", "--frames", "5", "--json", "nowhere/a.json"],
    ] {
        let (code, text) = dir.run(args);
        assert_eq!(code, 1, "{args:?}: {text}");
    }
    assert!(fs::metadata(dir.0.join("star.nes")).unwrap().len() > 10_000, "an input was overwritten");
}

#[test]
fn a_failed_command_leaves_no_older_file_behind() {
    let dir = Folder::new("stale");
    let old = ["a.png", "a-00000.png", "a-00002.png", "a.wav", "a.json", "a.md"];
    for args in [
        &["run", "missing.nes", "--png", "a.png"][..],
        &["shot", "missing.nes", "3", "a.png"],
        &["shot", "missing.nes", "3", "a.png", "--every", "2"],
        &["audio", "missing.nes", "3", "--wav", "a.wav"],
        &["scan", "missing", "--json", "a.json"],
        &["accuracycoin", "missing.nes", "missing.tsv", "--json", "a.json", "--md", "a.md", "--png", "a.png"],
    ] {
        old.iter().for_each(|name| dir.write(name, "old"));
        let (code, text) = dir.run(args);
        assert_eq!(code, 1, "{args:?}: {text}");
        let series = args.contains(&"--every");
        for name in old.iter().filter(|name| if series { name.contains('-') } else { args.contains(name) }) {
            assert!(!dir.has(name), "{args:?} left the old {name}");
        }
        assert!(fs::read_dir(&dir.0).unwrap().all(|f| !f.unwrap().path().to_string_lossy().ends_with(".part")));
    }
}

#[test]
fn a_wrong_command_line_is_a_usage_error() {
    let dir = Folder::new("usage");
    dir.write("list.txt", format!("{TITLE}\n"));
    dir.write("a.json", "old");
    for args in [
        &[][..],
        &["frobnicate"],
        &["run"],
        &["run", "star.nes", "extra"],
        &["run", "star.nes", "--frames", "abc"],
        &["run", "star.nes", "--frames", "0"],
        &["run", "star.nes", "--frames"],
        &["run", "star.nes", "--frmaes", "5"],
        &["suite"],
        &["suite", "list.txt", "--json", "a.json", "--fitler", "x"],
        &["suite", "list.txt", "--json", "--md", "a.md"],
        &["suite", "list.txt", "more.txt"],
        &["nestest", "star.nes"],
        &["accuracycoin", "star.nes", "a.tsv", "--partail"],
        &["statetest", "star.nes", "0"],
        &["statetest", "star.nes", "5", "5"],
        &["shot", "star.nes", "abc", "a.png"],
        &["shot", "star.nes", "5", "a.png", "--every", "x"],
        &["shot", "star.nes", "5", "a.png", "--from", "2"],
        &["shot", "star.nes", "5", "a.png", "--every", "1", "--from", "5"],
        &["shot", "star.nes", "5", "a.png", "--input", "0=Q"],
        &["shot", "star.nes", "5", "a.png", "--input", "5=A"],
        &["scan", ".", "--frames", "many"],
        &["audio", "star.nes", "x"],
        &["info", "star.nes", "5", "--until-pc", "C000"],
        &["info", "star.nes", "--trace", "5", "--until-pc", "C0"],
        &["trace", "star.nes", "5", "--last", "x"],
        &["inputs"],
        &["inventory"],
    ] {
        let (code, text) = dir.run(args);
        assert_eq!(code, 2, "{args:?}: {text}");
    }
    // Nothing was touched: which files were meant is not certain.
    assert_eq!(dir.read("a.json"), "old");
    assert_eq!(dir.run(&["--help"]).0, 0);
}

#[test]
fn a_nestest_log_must_be_complete_and_readable() {
    let dir = Folder::new("nestest");
    dir.write("t.nes", cartridge(&[0xA9, 0x05, 0x60])); // LDA #5; RTS
    let log = "C000  A9 05     LDA #$05    A:00 X:00 Y:00 P:24 SP:FD PPU:  0, 21 CYC:7\n\
               C002  60        RTS         A:05 X:00 Y:00 P:24 SP:FD PPU:  0, 27 CYC:9\n";
    let run = |log: &str| {
        dir.write("t.log", log);
        dir.run(&["nestest", "t.nes", "t.log"])
    };
    let (code, text) = run(log);
    assert!(code == 0 && text.contains("all 2 lines"), "{text}");
    for (bad, hint) in [
        (log.lines().next().unwrap().to_string(), "incomplete"),
        (String::new(), "no line"),
        (log.replace("A:05", "A:06"), "MISMATCH at log line 2"),
        (log.replace("CYC:9", "CYC:8"), "MISMATCH at log line 2"),
        (log.replace("A:05", "A:"), "line 2 can't be read"),
        (format!("junk\n{log}"), "line 1 can't be read"),
    ] {
        let (code, text) = run(&bad);
        assert!(code == 1 && text.contains(hint), "{hint}: {text}");
    }
    // The program notes its own errors at $0002 and $0003.
    dir.write("t.nes", cartridge(&[0xA9, 0x05, 0x85, 0x02, 0x60])); // STA $02
    let log = log.replace("C002  60        RTS ", "C002  85 02     STA ")
        + "C004  60        RTS         A:05 X:00 Y:00 P:24 SP:FD PPU:  0, 36 CYC:12\n";
    let (code, text) = run(&log);
    assert!(code == 1 && text.contains("$0002=05"), "{text}");
}

/// Behaves like AccuracyCoin at the end of a run: $35 while running, results
/// from $0400 on, its own count in $38 (passed) and $37 (all). Then runs `end`.
fn accuracy_rom(results: &[u8], passed: u8, total: u8, end: &[u8]) -> Vec<u8> {
    let mut code = store(0x35, 1);
    code.extend(wait_for_frames(3));
    for (i, &r) in results.iter().enumerate() {
        code.extend(store(0x400 + i as u16, r));
    }
    code.extend(store(0x38, passed));
    code.extend(store(0x37, total));
    code.extend(store(0x35, 0));
    code.extend([0xA9, 1]);
    code.extend(end);
    cartridge(&code)
}

#[test]
fn accuracycoin_needs_the_right_rom_its_end_and_its_own_count() {
    let dir = Folder::new("accuracy");
    let rows = "# x\nS\tone\t0400\nS\ttwo\t0401\nS\tdraw\t03FF\n";
    let check = |rom: Vec<u8>, table: &str, options: &[&str]| {
        let header = format!("# ROM SHA-256: {}\n# Scored tests: 2\n", sha256::hex(&rom));
        dir.write("ac.nes", &rom);
        dir.write("ac.tsv", table.replace("# x\n", &header));
        dir.write("ac.json", "old");
        let (code, text) = dir.run(&[&["accuracycoin", "ac.nes", "ac.tsv", "--json", "ac.json"], options].concat());
        (code, text, dir.has("ac.json").then(|| dir.read("ac.json")))
    };
    let good = || accuracy_rom(&[1, 5], 2, 2, &STAY);
    let (code, text, json) = check(good(), rows, &["--md", "ac.md"]);
    assert!(code == 0 && text.contains("AccuracyCoin: 2/2 passed"), "{text}");
    let json = json.unwrap();
    assert!(json.contains("\"passed\": 2,\n  \"total\": 2,\n  \"rom_tally_passed\": 2,\n  \"rom_tally_total\": 2"), "{json}");
    assert!(json.contains("\"verdict\": \"PASSED\"") && dir.read("ac.md").contains("2/2"));

    for (rom, hint) in [
        (accuracy_rom(&[1, 6], 1, 2, &STAY), "1 of 2 tests did not pass"),
        (accuracy_rom(&[1, 0], 2, 2, &STAY), "1 of 2 tests did not pass"),
        (accuracy_rom(&[1, 0xFF], 2, 2, &STAY), "1 of 2 tests did not pass"),
        (accuracy_rom(&[1, 1], 2, 3, &STAY), "the ROM counted 2/3"),
        (accuracy_rom(&[1, 1], 1, 2, &STAY), "the ROM counted 1/2"),
        (accuracy_rom(&[1, 1], 2, 2, &JAM), "the console locked up"),
    ] {
        let (code, text, json) = check(rom, rows, &[]);
        assert!(code == 1 && text.contains(hint), "{hint}: {text}");
        assert!(json.unwrap().contains("\"verdict\": \"FAILED\""));
    }
    // Bad tables and other ROMs are not run, and leave no report.
    for (table, hint) in [
        ("# x\nS\tone\t0400\n", "has 1"),
        ("# x\nS\tone\t0400\nS\ttwo\t0400\n", "already used"),
        ("# x\nS\tone\t0400\nS\ttwo\t0401\nbad line\n", "ac.tsv:5: not suite"),
        ("S\tone\t0400\nS\ttwo\t0401\n", "ROM SHA-256"),
        ("# ROM SHA-256: 0000000000000000000000000000000000000000000000000000000000000000\n# Scored tests: 1\nS\tone\t0400\n", "not the version"),
    ] {
        let (code, text, json) = check(good(), table, &[]);
        assert!(code == 1 && text.contains(hint) && json.is_none(), "{hint}: {text}");
    }
}

#[test]
fn a_partial_accuracycoin_table_never_looks_like_the_full_result() {
    let dir = Folder::new("partial");
    dir.write("ac.nes", accuracy_rom(&[1, 5, 6], 2, 3, &STAY));
    let run = |table: &str| {
        dir.write("ac.tsv", table);
        dir.run(&["accuracycoin", "ac.nes", "ac.tsv", "--partial", "--json", "ac.json", "--md", "ac.md"])
    };
    let (code, text) = run("S\tone\t0400\nS\ttwo\t0401\n");
    assert!(code == 0 && text.contains("PARTIAL") && !text.contains("AccuracyCoin: "), "{text}");
    let json = dir.read("ac.json");
    assert!(json.contains("\"partial\": true") && json.contains("\"verdict\": \"PARTIAL\""), "{json}");
    assert!(json.contains("\"partial_passed\": 2") && !json.contains("\n  \"passed\"") && !json.contains("\n  \"total\""), "{json}");
    assert!(dir.read("ac.md").contains("part of the tests"));
    assert_eq!(run("S\tthree\t0402\n").0, 1);
    assert_eq!(run("S\tone\n").0, 1);
    // Results the ROM's own count has no room for.
    dir.write("ac.nes", accuracy_rom(&[1, 1], 1, 2, &STAY));
    assert!(run("S\tone\t0400\nS\ttwo\t0401\n").1.contains("does not fit"));
}

#[test]
fn a_save_state_test_must_compare_something() {
    let dir = Folder::new("states");
    let (code, text) = dir.run(&["statetest", "star.nes", "90"]);
    assert!(code == 0 && text.contains("90 replayed frames"), "{text}");
    dir.write("jam.nes", cartridge(&JAM));
    let (code, text) = dir.run(&["statetest", "jam.nes", "30"]);
    assert!(code == 1 && text.contains("locked up"), "{text}");
    dir.write("still.nes", printing(&["PASSED"], &STAY));
    let (code, text) = dir.run(&["statetest", "still.nes", "30"]);
    assert!(code == 1 && text.contains("never changed"), "{text}");
}

#[test]
fn a_scan_needs_games_and_removes_only_its_own_pictures() {
    let dir = Folder::new("scan");
    fs::create_dir(dir.0.join("games")).unwrap();
    let scan = || dir.run(&["scan", "games", "--frames", "5", "--shots", "shots", "--json", "scan.json"]);
    let (code, text) = scan();
    assert!(code == 1 && text.contains("no game found") && !dir.has("scan.json") && !dir.has("shots"), "{text}");
    let (code, text) = dir.run(&["scan", "nowhere"]);
    assert!(code == 1 && text.contains("nowhere"), "{text}");

    fs::copy(dir.0.join("star.nes"), dir.0.join("games/star.nes")).unwrap();
    fs::create_dir(dir.0.join("shots")).unwrap();
    dir.write("shots/007.png", "holiday photo");
    let (code, text) = scan();
    assert!(code == 1 && text.contains("not from a scan") && dir.read("shots/007.png") == "holiday photo", "{text}");
    fs::remove_file(dir.0.join("shots/007.png")).unwrap();
    dir.write("shots/holiday.png", "photo");
    let (code, text) = scan();
    assert!(code == 0 && text.contains("1 ROMs: 1 run") && dir.has("shots/000.png"), "{text}");
    assert!(dir.read("scan.json").contains("\"verdict\": \"runs\""));
    // A picture of an earlier, longer scan would pass for one of this.
    dir.write("shots/001.png", "old");
    assert_eq!(scan().0, 0);
    assert!(!dir.has("shots/001.png") && dir.has("shots/holiday.png"));
}

#[test]
fn recorded_inputs_are_checked() {
    let dir = Folder::new("inputs");
    let hash = sha256::hex(&fs::read(dir.0.join("star.nes")).unwrap());
    dir.write("list.txt", format!("{TITLE}\n"));
    let check = |record: &str| {
        dir.write("inputs.sha256", record);
        dir.run(&["inputs", "inputs.sha256"])
    };
    let good = format!("# lists: list.txt\n{hash}  star.nes\n");
    let (code, text) = check(&good);
    assert!(code == 0 && text.contains("all 1 test inputs"), "{text}");
    let other = sha256::hex(b"other");
    for (record, hint) in [
        (format!("# lists: list.txt\n{other}  star.nes\n"), "star.nes: different file"),
        (format!("{good}{other}  gone.nes\n"), "gone.nes: missing"),
        (format!("# lists: list.txt\n{}  list.txt\n", sha256::hex(TITLE.as_bytes())), "not recorded"),
        (format!("{hash}  star.nes\n"), "lists"),
        ("# lists: list.txt\n".into(), "no file"),
    ] {
        let (code, text) = check(&record);
        assert!(code == 1 && text.contains(hint), "{hint}: {text}");
    }
}

#[test]
fn an_inventory_counts_files_contents_and_evidence() {
    let dir = Folder::new("inventory");
    fs::copy(dir.0.join("star.nes"), dir.0.join("copy.nes")).unwrap();
    dir.write("tone.nes", cartridge(&JAM));
    dir.write("a.txt", format!("{TITLE}\nstar.nes 90 crc=451F1C4B\ntone.nes 5 mixer info\n"));
    dir.write("b.txt", "copy.nes 60 crc=3BD430E6\ntone.nes 5\n");
    let (code, text) = dir.run(&["inventory", "a.txt", "b.txt"]);
    assert_eq!(code, 0, "{text}");
    for row in [
        "| a.txt | 3 | 2 | 2 | 2 |",
        "| b.txt | 2 | 2 | 2 | 2 |",
        "| together | 5 | 4 | 3 | 2 |",
        "| 1 | decided by the ROM itself |",
        "| 1 | compared with a picture",
    ] {
        assert!(text.contains(row), "{row} in {text}");
    }
    dir.write("b.txt", "absent.nes 5\n");
    assert_eq!(dir.run(&["inventory", "b.txt"]).0, 1);
}

#[test]
fn a_scan_report_cannot_replace_a_game() {
    let d = Folder::new("scan-input-clash");
    let bytes = fs::read(d.0.join("star.nes")).unwrap();
    d.write("second.nes", &bytes);

    let (code, _) = d.run(&[
        "scan", ".", "--frames", "5", "--json", "second.nes"
    ]);
    assert_eq!(code, 1);
    assert_eq!(fs::read(d.0.join("second.nes")).unwrap(), bytes);
}

#[test]
fn a_suite_report_cannot_replace_a_listed_input() {
    let d = Folder::new("suite-input-clash");
    let bytes = fs::read(d.0.join("star.nes")).unwrap();

    d.list(TITLE, &["--json", "star.nes"], 1);
    assert_eq!(fs::read(d.0.join("star.nes")).unwrap(), bytes);
}

#[test]
fn a_temporary_report_name_cannot_truncate_a_save() {
    let d = Folder::new("report-linked-save");
    d.write("game.sav", b"progress");
    fs::hard_link(
        d.0.join("game.sav"),
        d.0.join("pic.png.part")
    ).unwrap();

    let _ = d.run(&["shot", "star.nes", "1", "pic.png"]);
    assert_eq!(d.read("game.sav"), "progress");
}

#[test]
fn successful_reports_cannot_consume_each_other() {
    let d = Folder::new("report-part-clash");
    d.write("list.txt", TITLE);
    let (code, _) = d.run(&[
        "suite", "list.txt", "--json", "x.part", "--md", "x"
    ]);
    assert!(code != 0 || (d.has("x.part") && d.has("x")));
}

#[test]
fn an_unrelated_scan_note_does_not_authorize_deletion() {
    let d = Folder::new("foreign-scan-note");
    fs::create_dir(d.0.join("shots")).unwrap();
    d.write("shots/scan.txt", "my notes");
    d.write("shots/007.png", "holiday photo");

    let (code, _) = d.run(&[
        "scan", ".", "--frames", "5", "--shots", "shots"
    ]);
    assert_eq!(code, 1);
    assert_eq!(d.read("shots/scan.txt"), "my notes");
    assert_eq!(d.read("shots/007.png"), "holiday photo");
}

#[test]
fn a_lone_category_is_a_list_error() {
    let d = Folder::new("lone-category");
    for line in ["info\n", "exclusive\n"] {
        let text = d.list(line, &[], 1);
        assert!(text.contains("list.txt:1"), "{text}");
    }
}

#[test]
fn an_impossible_trace_history_is_a_usage_error() {
    let d = Folder::new("trace-capacity");
    let size = usize::MAX.to_string();
    assert_eq!(
        d.run(&["trace", "star.nes", "1", "--last", &size]).0,
        2
    );
}

#[test]
fn accepted_text_cannot_overrule_a_busy_or_failed_rom() {
    let d = Folder::new("accept-timeout");

    for code in [0x80, 2] {
        d.write("t.nes", reporting(code, "159A7A8F", &STAY));
        assert_ne!(
            d.status("t.nes", "20 accept=159A7A8F"),
            "PASS",
            "protocol result {code:02X}"
        );
    }

    d.write(
        "t.nes",
        printing(&["159A7A8F", "Failed #2"], &STAY)
    );
    assert_ne!(
        d.status("t.nes", "20 accept=159A7A8F"),
        "PASS"
    );
}
