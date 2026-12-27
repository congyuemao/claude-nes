//! Grading test ROMs: blargg's `$6000` protocol, verdicts printed on screen,
//! Holy Mapperel's board report and checksums of the final frame.

use std::path::{Path, PathBuf};

use nes_core::Nes;

use crate::args::{hex_number, whole_number};
use crate::script::Script;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Pass,
    Fail(u8),
    /// The ROM finished, but never said whether the console passed.
    Undecided,
    Timeout,
    Jammed,
    Error(String),
}

#[derive(Clone, Debug)]
pub struct TestResult {
    pub path: PathBuf,
    pub status: Status,
    pub text: String,
    pub frames: u32,
    /// How the verdict was reached ("$6000", "screen", "frame-crc", ...).
    pub method: &'static str,
}

impl TestResult {
    pub fn new(path: &Path, method: &'static str) -> TestResult {
        TestResult { path: path.to_path_buf(), status: Status::Timeout, text: String::new(), frames: 0, method }
    }

    fn with_status(mut self, status: Status, text: impl Into<String>) -> TestResult {
        self.status = status;
        self.text = text.into();
        self
    }

    /// The ROM was opened and its processor did not lock up. Whatever else it
    /// shows then is an observation.
    pub fn ran(&self) -> bool {
        !matches!(self.status, Status::Error(_) | Status::Jammed)
    }

    pub fn passed(&self) -> bool {
        self.status == Status::Pass
    }

    pub fn status_str(&self) -> String {
        match &self.status {
            Status::Pass => "PASS".into(),
            Status::Fail(c) => format!("FAIL({c})"),
            Status::Undecided => "UNDECIDED".into(),
            Status::Timeout => "TIMEOUT".into(),
            Status::Jammed => "JAMMED".into(),
            Status::Error(e) => format!("ERROR({e})"),
        }
    }

    pub fn summary_line(&self) -> String {
        format!("{:<10} {:>5}f  [{}]  {}", self.status_str(), self.frames, self.method, self.path.display())
    }
}

/// Load a test ROM. `pal` rewrites the header for PAL timing, for PAL-only
/// tests whose headers don't say so.
pub fn open(path: &Path, pal: bool) -> Result<Nes, String> {
    let mut data = std::fs::read(path).map_err(|e| e.to_string())?;
    if pal {
        force_pal_header(&mut data);
    }
    nes_core::load_game_at(path, &data).map_err(String::from)
}

/// Rewrite an iNES header as NES 2.0 with PAL timing (keeping mapper bits and
/// giving 8 KiB PRG RAM).
fn force_pal_header(data: &mut [u8]) {
    if data.len() >= 16 {
        data[7] = (data[7] & 0xF0) | 0x08;
        data[8] = 0;
        data[9] = 0;
        data[10] = 0x07;
        data[11] = if data[5] == 0 { 0x07 } else { 0 };
        data[12] = 0x01;
        data[13..16].fill(0);
    }
}

/// How long an end state must last: a crash or a further result in the half
/// second after a "Passed" takes the pass back.
const SETTLE_FRAMES: u32 = 30;

/// Run a test ROM that reports through `$6000` or prints a verdict, until it
/// does (or `max_frames` pass).
pub fn run(path: &Path, max_frames: u32, pal: bool, script: &Script) -> (TestResult, Option<Nes>) {
    let res = TestResult::new(path, "?");
    let mut nes = match open(path, pal) {
        Ok(nes) => nes,
        Err(e) => return (res.with_status(Status::Error(e), ""), None),
    };
    let res = grade(&mut nes, res, max_frames, script);
    (res, Some(nes))
}

fn grade(nes: &mut Nes, mut res: TestResult, max_frames: u32, script: &Script) -> TestResult {
    let mut reset_at: Option<u32> = None;
    let mut reset_done = false;
    let mut saw_signature = false;
    let mut last_screen = String::new();
    let mut stable_frames = 0;
    // The $6000 result, the text it came with and the frame it appeared in.
    let mut result: Option<(Status, String, u32)> = None;
    script.connect_devices(nes);
    for frame in 1..=max_frames {
        script.apply(nes, frame - 1);
        nes.run_frame();
        res.frames = frame;
        if nes.jammed {
            break;
        }
        if blargg_signature(nes) {
            saw_signature = true;
            res.method = "$6000";
            let st = nes.peek(0x6000);
            if st != 0x81 {
                reset_done = false;
            }
            match st {
                // One reset per request: wait until the ROM clears $81 before honoring another.
                0x81 if reset_at.is_none() && !reset_done => reset_at = Some(frame + 8),
                code if code < 0x80 => {
                    let text = blargg_text(nes);
                    let status = blargg_verdict(code, &text);
                    match &result {
                        Some((s, t, since)) if *s == status && *t == text => {
                            if frame - since >= SETTLE_FRAMES {
                                res.frames = *since;
                                return res.with_status(status, text);
                            }
                        }
                        _ => result = Some((status, text, frame)),
                    }
                }
                _ => result = None,
            }
            if reset_at.is_some_and(|r| frame >= r) {
                nes.reset();
                reset_at = None;
                reset_done = true;
            }
        } else if !saw_signature && frame % 15 == 0 && frame >= 30 {
            let text = screen_text(nes);
            if text == last_screen {
                stable_frames += 15;
            } else {
                stable_frames = 0;
                last_screen = text.clone();
            }
            if stable_frames >= SETTLE_FRAMES {
                if let Some(status) = screen_verdict(&text) {
                    res.method = "screen";
                    return res.with_status(status, text);
                }
            }
        }
    }
    let text = if saw_signature { blargg_text(nes) } else { screen_text(nes) };
    let status = if nes.jammed { Status::Jammed } else { Status::Timeout };
    res.with_status(status, text)
}

fn blargg_signature(nes: &Nes) -> bool {
    nes.peek(0x6001) == 0xDE && nes.peek(0x6002) == 0xB0 && nes.peek(0x6003) == 0x61
}

/// The zero-terminated text blargg's tests leave at `$6004`.
fn blargg_text(nes: &Nes) -> String {
    (0..4000u16).map(|i| nes.peek(0x6004 + i)).take_while(|&c| c != 0).map(char::from).collect()
}

/// Text currently in nametable 0 (blargg's older tests draw ASCII tiles).
pub fn screen_text(nes: &Nes) -> String {
    let mut s = String::new();
    for row in 0..30u16 {
        let line: String = (0..32u16)
            .map(|col| nes.cart.ppu_peek(0x2000 + row * 32 + col))
            .map(|t| if (0x20..0x7F).contains(&t) { t as char } else { ' ' })
            .collect();
        let line = line.trim_end();
        if !line.is_empty() {
            s.push_str(line);
            s.push('\n');
        }
    }
    s
}

/// What a whole line of a test program's text says about the result.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mark {
    Pass,
    Fail(u8),
}

/// The lines blargg's and bisqwit's programs end with when everything passed.
/// Only the complete line counts: "NOT PASSED" or "Press A to pass" is none.
fn is_pass_line(line: &str) -> bool {
    matches!(line, "Passed" | "PASSED" | "All tests complete")
        || line
            .strip_prefix("All ")
            .and_then(|l| l.strip_suffix(" tests passed"))
            .is_some_and(|n| whole_number::<u32>(n).is_some_and(|n| n > 0))
}

/// Failures, in contrast, are recognised generously: any line with one of
/// these words ("Failed #3", "FAIL OP :", "Errors: 2", "BASIC TIMING WRONG",
/// "NOT PASSED"). The first number in that line is the failing test.
fn fail_code(line: &str) -> Option<u8> {
    let line = line.to_ascii_uppercase();
    let words: Vec<&str> = line.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let bad = |w: &&str| w.starts_with("FAIL") || ["ERROR", "ERRORS", "WRONG"].contains(w);
    let denied = words.windows(2).any(|w| w[0] == "NOT" && w[1].starts_with("PASS"));
    if !denied && !words.iter().any(bad) {
        return None;
    }
    let code = words.iter().find_map(|w| whole_number::<u8>(w)).unwrap_or(1);
    Some(code.max(1))
}

/// The end state a text states: a failure anywhere in it, or else a pass in
/// its last line. A "Passed" further up belongs to an earlier part of a test
/// that is still running.
fn end_state(text: &str) -> Option<Mark> {
    let lines = || text.lines().map(str::trim).filter(|l| !l.is_empty());
    if let Some(code) = lines().find_map(fail_code) {
        return Some(Mark::Fail(code));
    }
    lines().next_back().filter(|l| is_pass_line(l)).map(|_| Mark::Pass)
}

/// Code 0 at $6000 only says that the program came to its end. Some of
/// blargg's programs then print "Done" or nothing, because a person has to
/// judge what was heard or seen, so a pass must also be stated in the text.
fn blargg_verdict(code: u8, text: &str) -> Status {
    match (code, end_state(text)) {
        (0, Some(Mark::Pass)) => Status::Pass,
        (0, Some(Mark::Fail(code))) => Status::Fail(code),
        (0, None) => Status::Undecided,
        (code, _) => Status::Fail(code),
    }
}

fn screen_verdict(text: &str) -> Option<Status> {
    // blargg's 2005-era tests print only a result code: "$01" = passed, "$NN" = failed test NN.
    if let Some(code) = text.trim().strip_prefix('$').and_then(|hex| hex_number(hex, 2)) {
        return Some(if code == 1 { Status::Pass } else { Status::Fail(code as u8) });
    }
    end_state(text).map(|mark| match mark {
        Mark::Pass => Status::Pass,
        Mark::Fail(code) => Status::Fail(code),
    })
}

/// Tests that print values instead of a verdict: pass if a word of the final
/// text is one of the results documented as correct. These programs end
/// without a verdict, so running to the last frame is their normal end. But not
/// if they use the `$6000` protocol: then they say themselves whether they have
/// come to their end. A ROM that can't be opened, locks up or reports a failure
/// itself, wherever, never passes.
pub fn run_accept(path: &Path, frames: u32, pal: bool, script: &Script, accept: &[String]) -> TestResult {
    let (mut res, _) = run(path, frames, pal, script);
    let unfinished = res.status == Status::Timeout && res.method == "$6000";
    res.method = "accept";
    if let (Status::Timeout, Some(Mark::Fail(code))) = (&res.status, end_state(&res.text)) {
        res.status = Status::Fail(code);
    } else if matches!(res.status, Status::Pass | Status::Undecided | Status::Timeout) && !unfinished {
        let shown = |a: &String| res.text.split_whitespace().any(|word| word.eq_ignore_ascii_case(a));
        res.status = if accept.iter().any(shown) { Status::Pass } else { Status::Fail(1) };
    }
    res
}

/// The mapper number a Holy Mapperel file name starts with (`M4_P128K.nes`,
/// `M78.3_P128K_C64K.nes`).
pub fn holy_mapper(path: &Path) -> Option<u32> {
    let name = path.file_name()?.to_str()?.strip_prefix('M')?;
    let digits = name.len() - name.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    whole_number(&name[..digits])
}

/// Holy Mapperel (https://github.com/pinobatch/holy-mapperel): the ROM detects
/// the board, tests PRG/CHR/WRAM/IRQ and prints the detected mapper number plus
/// a 4-digit detailed result ("0000" = everything as expected). The expected
/// mapper comes from the file name (e.g. `M4_P128K.nes`).
pub fn run_holy_mapperel(path: &Path, max_frames: u32) -> TestResult {
    let mut res = TestResult::new(path, "holy");
    let Some(expected) = holy_mapper(path) else {
        return res.with_status(Status::Error("the file name does not start with M and a mapper number".into()), "");
    };
    let mut nes = match open(path, false) {
        Ok(nes) => nes,
        Err(e) => return res.with_status(Status::Error(e), ""),
    };
    let mut before = String::new();
    for f in 1..=max_frames {
        nes.run_frame();
        if nes.jammed {
            res.frames = f;
            return res.with_status(Status::Jammed, screen_text(&nes));
        }
        if f % SETTLE_FRAMES != 0 {
            continue;
        }
        res.frames = f;
        let text = screen_text(&nes);
        if text == before {
            if let Some(status) = holy_verdict(&text, expected) {
                return res.with_status(status, text);
            }
        }
        before = text;
    }
    res.frames = max_frames;
    res.with_status(Status::Timeout, screen_text(&nes))
}

fn holy_verdict(text: &str, expected: u32) -> Option<Status> {
    let detail = text.lines().find_map(|l| {
        let d = l[l.find(": ")? + 2..].trim();
        hex_number(d, 4)
    })?;
    let mapper = text.split_whitespace().next().and_then(whole_number::<u32>);
    Some(if mapper == Some(expected) && detail == 0 { Status::Pass } else { Status::Fail(1) })
}

/// Run the ROM and compare the CRC32 of the picture after each of the given
/// numbers of frames (the palette indices, or with `ntsc` the RGBA output of
/// the NTSC filter). The run ends with the last of them.
pub fn run_frame_crc(path: &Path, expected: &[(u32, u32)], script: &Script, ntsc: bool) -> TestResult {
    let mut res = TestResult::new(path, "frame-crc");
    let mut nes = match open(path, false) {
        Ok(nes) => nes,
        Err(e) => return res.with_status(Status::Error(e), ""),
    };
    script.connect_devices(&mut nes);
    let mut seen = Vec::new();
    for &(until, want) in expected {
        while res.frames < until && !nes.jammed {
            script.apply(&mut nes, res.frames);
            nes.run_frame();
            res.frames += 1;
        }
        let crc = if ntsc { ntsc_frame_crc(&nes) } else { frame_crc(&nes) };
        seen.push((res.frames, crc, want));
    }
    let text: Vec<String> = seen
        .iter()
        .map(|(frame, crc, want)| {
            let at = if expected.len() > 1 { format!("{frame}: ") } else { String::new() };
            format!("{at}frame crc {crc:08X}, expected {want:08X}")
        })
        .collect();
    let status = if nes.jammed {
        Status::Jammed
    } else if !seen.is_empty() && seen.iter().all(|(_, crc, want)| crc == want) {
        Status::Pass
    } else {
        Status::Fail(1)
    };
    res.with_status(status, text.join("; "))
}

fn ntsc_frame_crc(nes: &Nes) -> u32 {
    let mut rgba = Vec::new();
    nes_core::ntsc::NtscFilter::new().render(nes.frame_buffer(), nes.ppu.ntsc_line_phases(), &mut rgba);
    let mut c = nes_cart::rom::Crc32::new();
    c.update(&rgba);
    c.finish()
}

fn frame_crc(nes: &Nes) -> u32 {
    let mut c = nes_cart::rom::Crc32::new();
    for &px in nes.frame_buffer() {
        c.update(&px.to_le_bytes());
    }
    c.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn end_states_that_pass() {
        for text in [
            "$01",
            "  $01  \n",
            "SPRITE HIT BASICS\n  PASSED\n",
            " thorough_test\n Passed\n",
            "Running tests...\n 01-implied\n All tests complete",
            "04-dummy_reads_apu\n\nPassed\nAll 4 tests passed\n\n\n",
        ] {
            assert_eq!(screen_verdict(text), Some(Status::Pass), "{text}");
        }
    }

    #[test]
    fn end_states_that_fail_with_their_number() {
        for (text, code) in [
            ("$04\n", 4),
            ("$00", 0),
            ("Test 3\nFailed #3", 3),
            ("SPRITE HIT BASICS\n  FAILED: #12\n", 12),
            ("MMC3 IRQ COUNTER\nFAILED #5", 5),
            ("x\nFailed\n", 1),
            ("x\nError 7\n", 7),
            ("Running tests...\n 6B ARR #n\n Errors: 2\n All tests complete", 2),
            ("6502 TIMING TEST\n FAIL OP : EA", 1),
            ("BASIC TIMING WRONG", 1),
            ("Failed #3\n\nWhile running test 2 of 15", 3),
        ] {
            assert_eq!(screen_verdict(text), Some(Status::Fail(code)), "{text}");
        }
    }

    #[test]
    fn a_word_like_pass_is_not_a_pass() {
        for text in [
            "",
            "Running...",
            "BYPASS",
            "PASS",
            "PRESS A TO PASS",
            "Passed?",
            "Not yet passed",
            "All tests",
            "All 0 tests passed",
            "All  tests passed",
            "3 of 4 tests passed",
            "$1",
            "$001",
            "$01 $02",
            "Passed\nTest 2 of 3",
            "All tests complete\nPress A",
        ] {
            assert_eq!(screen_verdict(text), None, "{text}");
        }
    }

    #[test]
    fn a_failure_outweighs_any_pass_on_the_same_screen() {
        for text in ["NOT PASSED", "ERROR\nPASSED", "FAILED #3\nPassed", "Passed\nFailed", "1 test failed\nAll tests complete"] {
            assert!(matches!(screen_verdict(text), Some(Status::Fail(_))), "{text}");
        }
    }

    #[test]
    fn code_0_at_6000_needs_a_pass_in_the_text() {
        assert_eq!(blargg_verdict(0, "01-basics\n\nPassed\n"), Status::Pass);
        assert_eq!(blargg_verdict(0, "\nAll 15 tests passed\n\n\n"), Status::Pass);
        // blargg's "listen to it yourself" endings, and an empty one.
        for text in ["noise channel mixing test\n\n3. Should play short tone.\n", "x\n\nDone\n", "", "Passed\nmore"] {
            assert_eq!(blargg_verdict(0, text), Status::Undecided, "{text}");
        }
        assert_eq!(blargg_verdict(0, "Failed #2\nPassed"), Status::Fail(2));
        assert_eq!(blargg_verdict(3, "Passed"), Status::Fail(3));
        assert_eq!(blargg_verdict(1, ""), Status::Fail(1));
    }

    #[test]
    fn holy_reports_need_the_right_mapper_and_no_errors() {
        let report = |mapper: &str, detail: &str| format!("{mapper} NROM\n  32\n   : {detail}\n");
        assert_eq!(holy_verdict(&report("004", "0000"), 4), Some(Status::Pass));
        assert_eq!(holy_verdict(&report("004", "0100"), 4), Some(Status::Fail(1)));
        assert_eq!(holy_verdict(&report("001", "0000"), 4), Some(Status::Fail(1)));
        assert_eq!(holy_verdict(&report("???", "0000"), 4), Some(Status::Fail(1)));
        assert_eq!(holy_verdict("004 NROM\n  32\n", 4), None);
        assert_eq!(holy_verdict(&report("004", "000"), 4), None);
    }

    #[test]
    fn holy_file_names_state_the_mapper() {
        let mapper = |name: &str| holy_mapper(&Path::new("roms").join(name));
        assert_eq!(mapper("M4_P128K.nes"), Some(4));
        assert_eq!(mapper("M78.3_P128K_C64K.nes"), Some(78));
        for name in ["P128K.nes", "M_4.nes", "m4.nes", "mapper4.nes"] {
            assert_eq!(mapper(name), None, "{name}");
        }
    }

    #[test]
    fn a_missing_rom_never_passes_whatever_is_accepted() {
        let path = std::env::temp_dir().join("nes-headless-no-such-rom.nes");
        let script = Script::default();
        for accept in [vec![String::new()], vec!["ERROR".into()], vec![]] {
            let res = run_accept(&path, 10, false, &script, &accept);
            assert!(matches!(res.status, Status::Error(_)), "{accept:?}");
        }
        assert!(!run(&path, 10, false, &script).0.ran());
        assert!(!run_frame_crc(&path, &[(10, 0)], &script, false).ran());
        assert!(!run_holy_mapperel(&path, 10).ran());
    }
}
