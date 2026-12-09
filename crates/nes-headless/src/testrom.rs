//! Grading test ROMs: blargg's `$6000` protocol, verdicts printed on screen,
//! Holy Mapperel's board report and checksums of the final frame.

use std::path::{Path, PathBuf};

use nes_core::Nes;

use crate::script::Script;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Pass,
    Fail(u8),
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

    pub fn passed(&self) -> bool {
        self.status == Status::Pass
    }

    pub fn status_str(&self) -> String {
        match &self.status {
            Status::Pass => "PASS".into(),
            Status::Fail(c) => format!("FAIL({c})"),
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
    script.connect_devices(nes);
    for frame in 1..=max_frames {
        script.apply(nes, frame - 1);
        nes.run_frame();
        res.frames = frame;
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
                s if s < 0x80 => {
                    let status = if s == 0 { Status::Pass } else { Status::Fail(s) };
                    return res.with_status(status, blargg_text(nes));
                }
                _ => {}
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
            if stable_frames >= 30 {
                if let Some(status) = screen_verdict(&text) {
                    res.method = "screen";
                    return res.with_status(status, text);
                }
            }
        }
        if nes.jammed {
            break;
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

fn screen_verdict(text: &str) -> Option<Status> {
    let up = text.to_ascii_uppercase();
    // blargg's 2005-era tests print only a result code: "$01" = passed, "$NN" = failed test NN.
    let trimmed = up.trim();
    if trimmed.len() == 3 && trimmed.starts_with('$') {
        if let Ok(code) = u8::from_str_radix(&trimmed[1..], 16) {
            return Some(if code == 1 { Status::Pass } else { Status::Fail(code) });
        }
    }
    if up.contains("ALL TESTS COMPLETE") && !up.contains("FAIL") && !up.contains("ERROR") {
        return Some(Status::Pass);
    }
    if up.contains("FAIL") {
        // The last number on screen is usually the failing test ("#3", "FAILED: 3").
        let code = up
            .split(|c: char| !c.is_ascii_digit())
            .filter(|s| !s.is_empty())
            .last()
            .and_then(|s| s.parse::<u8>().ok())
            .unwrap_or(1);
        return Some(Status::Fail(code.max(1)));
    }
    if up.contains("PASS") {
        return Some(Status::Pass);
    }
    None
}

/// Tests that print values instead of a verdict: pass if the screen shows one
/// of the results documented as correct.
pub fn run_accept(path: &Path, frames: u32, pal: bool, script: &Script, accept: &[String]) -> TestResult {
    let (mut res, _) = run(path, frames, pal, script);
    let shown = res.text.to_ascii_uppercase();
    let ok = accept.iter().any(|a| shown.contains(&a.to_ascii_uppercase()));
    res.status = if ok { Status::Pass } else { Status::Fail(1) };
    res.method = "accept";
    res
}

/// Holy Mapperel (https://github.com/pinobatch/holy-mapperel): the ROM detects
/// the board, tests PRG/CHR/WRAM/IRQ and prints the detected mapper number plus
/// a 4-digit detailed result ("0000" = everything as expected). The expected
/// mapper comes from the file name (e.g. `M4_P128K.nes`).
pub fn run_holy_mapperel(path: &Path, max_frames: u32) -> TestResult {
    let res = TestResult::new(path, "holy");
    let expected: Option<u32> = path
        .file_name()
        .and_then(|n| n.to_str())
        .and_then(|n| n.strip_prefix('M'))
        .map(|n| n.chars().take_while(|c| c.is_ascii_digit()).collect::<String>())
        .and_then(|d| d.parse().ok());
    let mut nes = match open(path, false) {
        Ok(nes) => nes,
        Err(e) => return res.with_status(Status::Error(e), ""),
    };
    let mut res = res;
    for f in 1..=max_frames {
        nes.run_frame();
        res.frames = f;
        if f % 30 != 0 {
            continue;
        }
        let text = screen_text(&nes);
        let detail = text.lines().find_map(|l| {
            let d = l[l.find(": ")? + 2..].trim();
            (d.len() == 4 && d.chars().all(|c| c.is_ascii_hexdigit())).then(|| d.to_string())
        });
        if let Some(d) = detail {
            let mapper: Option<u32> =
                text.lines().next().and_then(|l| l.split_whitespace().next()).and_then(|t| t.parse().ok());
            let status = if mapper == expected && d == "0000" { Status::Pass } else { Status::Fail(1) };
            return res.with_status(status, text);
        }
    }
    res
}

/// Run a fixed number of frames, then compare the CRC32 of the final frame
/// (the palette indices, or with `ntsc` the RGBA output of the NTSC filter).
pub fn run_frame_crc(path: &Path, frames: u32, expected: u32, script: &Script, ntsc: bool) -> TestResult {
    let mut res = TestResult::new(path, "frame-crc");
    res.frames = frames;
    let mut nes = match open(path, false) {
        Ok(nes) => nes,
        Err(e) => return res.with_status(Status::Error(e), ""),
    };
    script.play(&mut nes, frames);
    let crc = if ntsc { ntsc_frame_crc(&nes) } else { frame_crc(&nes) };
    let status = if crc == expected { Status::Pass } else { Status::Fail(1) };
    res.with_status(status, format!("frame crc {crc:08X}, expected {expected:08X}"))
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
    fn screen_verdicts() {
        assert_eq!(screen_verdict("$01"), Some(Status::Pass));
        assert_eq!(screen_verdict("$04\n"), Some(Status::Fail(4)));
        assert_eq!(screen_verdict("All tests complete"), Some(Status::Pass));
        assert_eq!(screen_verdict("Test 3\nFailed #3"), Some(Status::Fail(3)));
        assert_eq!(screen_verdict("Passed"), Some(Status::Pass));
        assert_eq!(screen_verdict("Running..."), None);
    }
}
