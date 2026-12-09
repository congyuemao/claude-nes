//! Test ROM grading, screenshots, suites and ROM-directory scans.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use nes_core::{palette, Nes, HEIGHT, WIDTH};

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
    pub method: &'static str,
}

impl TestResult {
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

fn blargg_signature(nes: &Nes) -> bool {
    nes.peek(0x6001) == 0xDE && nes.peek(0x6002) == 0xB0 && nes.peek(0x6003) == 0x61
}

fn blargg_text(nes: &Nes) -> String {
    let mut s = String::new();
    for i in 0..4000u16 {
        let c = nes.peek(0x6004 + i);
        if c == 0 {
            break;
        }
        s.push(c as char);
    }
    s
}

/// Text currently in nametable 0 (blargg's older tests draw ASCII tiles).
pub fn screen_text(nes: &Nes) -> String {
    let mut s = String::new();
    for row in 0..30u16 {
        let mut line = String::new();
        for col in 0..32u16 {
            let t = nes.cart.ppu_peek(0x2000 + row * 32 + col);
            line.push(if (0x20..0x7F).contains(&t) { t as char } else { ' ' });
        }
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
        // Try to extract an error number like "#3" / "FAILED: 3"
        let code = up
            .split(|c: char| !c.is_ascii_digit())
            .filter(|s| !s.is_empty())
            .last()
            .and_then(|s| s.parse::<u8>().ok())
            .unwrap_or(1);
        return Some(Status::Fail(code.max(1)));
    }
    if up.contains("PASSED") || up.contains("PASS") && !up.contains("FAIL") {
        return Some(Status::Pass);
    }
    None
}

pub fn run_test_rom(path: &Path, max_frames: u32, png_out: Option<&str>) -> TestResult {
    run_test_rom_ex(path, max_frames, png_out, false)
}

/// Rewrite an iNES header as NES 2.0 with PAL timing (keeping mapper bits and giving
/// 8 KiB PRG RAM), for PAL-only test ROMs whose headers don't declare the region.
fn force_pal_header(data: &mut [u8]) {
    if data.len() >= 16 {
        data[7] = (data[7] & 0xF0) | 0x08;
        data[8] = 0;
        data[9] = 0;
        data[10] = 0x07;
        data[11] = if data[5] == 0 { 0x07 } else { 0 };
        data[12] = 0x01;
        for b in &mut data[13..16] {
            *b = 0;
        }
    }
}

pub fn run_test_rom_ex(path: &Path, max_frames: u32, png_out: Option<&str>, pal: bool) -> TestResult {
    run_test_rom_input(path, max_frames, png_out, pal, None)
}

pub fn run_test_rom_input(path: &Path, max_frames: u32, png_out: Option<&str>, pal: bool, input: Option<&str>) -> TestResult {
    let script = input.map(parse_input).unwrap_or_default();
    let mut res = TestResult { path: path.to_path_buf(), status: Status::Timeout, text: String::new(), frames: 0, method: "?" };
    let data = match std::fs::read(path) {
        Ok(mut d) => {
            if pal {
                force_pal_header(&mut d);
            }
            d
        }
        Err(e) => {
            res.status = Status::Error(e.to_string());
            return res;
        }
    };
    let mut nes = match Nes::from_rom(&data) {
        Ok(n) => n,
        Err(e) => {
            res.status = Status::Error(e);
            return res;
        }
    };
    let mut reset_at: Option<u32> = None;
    let mut reset_done = false;
    let mut saw_signature = false;
    let mut last_screen = String::new();
    let mut stable_frames = 0;
    prepare_devices(&mut nes, &script);
    for frame in 1..=max_frames {
        apply_input(&mut nes, &script, frame);
        nes.run_frame();
        res.frames = frame;
        if blargg_signature(&nes) {
            saw_signature = true;
            res.method = "$6000";
            let st = nes.peek(0x6000);
            if st != 0x81 {
                reset_done = false;
            }
            match st {
                0x80 => {}
                0x81 => {
                    // One reset per request: wait until the ROM clears $81 before honoring another.
                    if reset_at.is_none() && !reset_done {
                        reset_at = Some(frame + 8);
                    }
                }
                s if s < 0x80 => {
                    res.text = blargg_text(&nes);
                    res.status = if s == 0 { Status::Pass } else { Status::Fail(s) };
                    break;
                }
                _ => {}
            }
            if let Some(r) = reset_at {
                if frame >= r {
                    nes.reset();
                    reset_at = None;
                    reset_done = true;
                }
            }
        } else if !saw_signature && frame % 15 == 0 && frame >= 30 {
            let text = screen_text(&nes);
            if text == last_screen {
                stable_frames += 15;
            } else {
                stable_frames = 0;
                last_screen = text.clone();
            }
            if stable_frames >= 30 {
                if let Some(v) = screen_verdict(&text) {
                    res.method = "screen";
                    res.text = text;
                    res.status = v;
                    break;
                }
            }
        }
        if nes.jammed {
            res.status = Status::Jammed;
            res.text = if saw_signature { blargg_text(&nes) } else { screen_text(&nes) };
            break;
        }
    }
    if res.status == Status::Timeout {
        res.text = if saw_signature { blargg_text(&nes) } else { screen_text(&nes) };
    }
    if let Some(p) = png_out {
        let _ = save_png(&nes, p);
    }
    res
}

/// AccuracyCoin (https://github.com/100thCoin/AccuracyCoin): press Start on the menu to run
/// all tests, wait until the result table is drawn, then read each test's result byte.
/// Result byte: 0 = not run, $FF = skipped, bit 0 set = pass (other bits select which
/// acceptable behavior), otherwise fail with an error code.
pub fn run_accuracycoin(rom: &Path, table: &Path, json: Option<&str>, md: Option<&str>, png: Option<&str>) -> ExitCode {
    let data = std::fs::read(rom).expect("read rom");
    let mut nes = Nes::from_rom(&data).expect("load rom");
    let tests: Vec<(String, String, u16)> = std::fs::read_to_string(table)
        .expect("read table")
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            Some((f.first()?.to_string(), f.get(1)?.to_string(), u16::from_str_radix(f.get(2)?, 16).ok()?))
        })
        .collect();
    const RUNNING_ALL: u16 = 0x35;
    const TEST_TALLY: u16 = 0x37;
    const PASS_TALLY: u16 = 0x38;
    let mut started = false;
    let mut done_frames = 0;
    for f in 0..20_000u32 {
        nes.set_buttons(0, if (60..70).contains(&f) { nes_core::BUTTON_START } else { 0 });
        nes.run_frame();
        if nes.peek(RUNNING_ALL) != 0 {
            started = true;
        }
        if started && nes.peek(RUNNING_ALL) == 0 && nes.peek(TEST_TALLY) != 0 {
            done_frames += 1;
            if done_frames > 30 {
                println!("all tests finished after {f} frames");
                break;
            }
        }
    }
    let mut pass = 0;
    let mut total = 0;
    let mut rows = Vec::new();
    for (suite, name, addr) in &tests {
        if *addr < 0x400 {
            continue; // "DRAW" informational entries store on page 3
        }
        let v = nes.peek(*addr);
        let status = match v {
            0 => "NOT RUN".to_string(),
            0xFF => "SKIPPED".to_string(),
            v if v & 1 == 1 => "PASS".to_string(),
            v => format!("FAIL (error {:X})", v >> 2),
        };
        total += 1;
        if v != 0xFF && v & 1 == 1 {
            pass += 1;
        }
        println!("{:<10} {:<28} {:<40} {}", if v & 1 == 1 && v != 0xFF { "PASS" } else { "-" }, suite, name, status);
        rows.push((suite.clone(), name.clone(), status));
    }
    println!(
        "\nAccuracyCoin: {pass}/{total} passed (ROM's own tally: {}/{})",
        nes.peek(PASS_TALLY),
        nes.peek(TEST_TALLY)
    );
    if let Some(p) = png {
        let _ = save_png(&nes, p);
    }
    if let Some(j) = json {
        let items: Vec<String> = rows
            .iter()
            .map(|(s, n, st)| {
                format!(
                    "    {{\"suite\": \"{}\", \"test\": \"{}\", \"status\": \"{}\", \"passed\": {}}}",
                    json_escape(s),
                    json_escape(n),
                    json_escape(st),
                    st == "PASS"
                )
            })
            .collect();
        let s = format!(
            "{{\n  \"passed\": {pass},\n  \"total\": {total},\n  \"rom_tally_passed\": {},\n  \"rom_tally_total\": {},\n  \"tests\": [\n{}\n  ]\n}}\n",
            nes.peek(PASS_TALLY),
            nes.peek(TEST_TALLY),
            items.join(",\n")
        );
        let _ = std::fs::write(j, s);
    }
    if let Some(m) = md {
        let mut s = format!("# AccuracyCoin results\n\n**{pass} / {total} passed**\n\n| Suite | Test | Result |\n|---|---|---|\n");
        for (su, n, st) in &rows {
            s.push_str(&format!("| {su} | {n} | {st} |\n"));
        }
        let _ = std::fs::write(m, s);
    }
    ExitCode::SUCCESS
}

/// tepples' volume_tests: after pressing A the ROM plays 12 tones (square 1 at four duties,
/// both squares, triangle, two noise modes, a DMC DAC square) three times. Each tone's
/// level is measured as a robust peak-to-peak value (95th - 5th percentile of its middle
/// 60%), normalised by tone 3, and compared with levels measured the same way from the
/// hardware recording shipped with the test (recordings/nes-001.ogg).
pub fn run_volume_test(path: &Path, frames: u32, reference: &Path) -> TestResult {
    let mut res = TestResult { path: path.to_path_buf(), status: Status::Timeout, text: String::new(), frames, method: "audio-vs-hw" };
    let refs: Vec<f64> = std::fs::read_to_string(reference)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.split('#').next().and_then(|v| v.trim().parse().ok()))
        .collect();
    let data = match std::fs::read(path) {
        Ok(d) => d,
        Err(e) => {
            res.status = Status::Error(e.to_string());
            return res;
        }
    };
    let mut nes = match Nes::from_rom(&data) {
        Ok(n) => n,
        Err(e) => {
            res.status = Status::Error(e);
            return res;
        }
    };
    let rate = 44_100usize;
    nes.enable_audio(rate as u32);
    let mut d = Vec::new();
    for f in 0..frames {
        nes.set_buttons(0, if (60..66).contains(&f) { nes_core::BUTTON_A } else { 0 });
        nes.run_frame();
        nes.take_audio(&mut d);
    }
    let win = rate / 100;
    let env: Vec<f64> = d.chunks(win).map(|w| (w.iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / w.len() as f64).sqrt()).collect();
    let thr = (env.iter().cloned().fold(0.0, f64::max) * 0.03).max(1e-4);
    let mut segs = Vec::new();
    let mut i = 0;
    while i < env.len() {
        if env[i] > thr {
            let mut j = i;
            while j < env.len() && env[j] > thr {
                j += 1;
            }
            if j - i >= 15 {
                segs.push((i * win, j * win));
            }
            i = j;
        } else {
            i += 1;
        }
    }
    let amp = |a: usize, b: usize| {
        let x = &d[a..b.min(d.len())];
        let m = x.len() / 5;
        let mut v: Vec<f64> = x[m..x.len() - m].iter().map(|s| *s as f64).collect();
        v.sort_by(|p, q| p.partial_cmp(q).unwrap());
        let pct = |p: f64| v[((v.len() - 1) as f64 * p).round() as usize];
        pct(0.95) - pct(0.05)
    };
    if segs.len() < 36 || refs.len() < 36 {
        res.status = Status::Fail(2);
        res.text = format!("found {} tone segments (expected 36), {} reference values", segs.len(), refs.len());
        return res;
    }
    let amps: Vec<f64> = segs[..36].iter().map(|&(a, b)| amp(a, b)).collect();
    let errs: Vec<f64> = (0..36).map(|k| ((amps[k] / amps[2]) / refs[k]).ln().abs()).collect();
    let mean = |idx: &[usize]| (idx.iter().map(|&k| errs[k]).sum::<f64>() / idx.len() as f64).exp() - 1.0;
    let all: Vec<usize> = (0..36).collect();
    let sq: Vec<usize> = (0..36).filter(|k| k % 12 < 8).collect();
    let tri: Vec<usize> = (0..36).filter(|k| k % 12 == 8).collect();
    let noi: Vec<usize> = (0..36).filter(|k| k % 12 == 9 || k % 12 == 10).collect();
    let dmc: Vec<usize> = (0..36).filter(|k| k % 12 == 11).collect();
    let total = mean(&all);
    res.text = format!(
        "mean level error vs NES-001 recording {:.1}% (squares {:.1}%, triangle {:.1}%, noise {:.1}%, DMC {:.1}%)",
        total * 100.0,
        mean(&sq) * 100.0,
        mean(&tri) * 100.0,
        mean(&noi) * 100.0,
        mean(&dmc) * 100.0
    );
    res.status = if total < 0.06 { Status::Pass } else { Status::Fail(1) };
    res
}

/// blargg's apu_mixer tests beep, play a channel's tone together with the inverse
/// waveform on the DMC DAC, then beep again. With correct relative volumes and
/// non-linear mixing the middle part cancels to near silence. We measure the loudest
/// 100 ms window between the beeps and require it to stay below 10% of the beep level.
pub fn run_apu_mixer(path: &Path, frames: u32) -> TestResult {
    let mut res = TestResult { path: path.to_path_buf(), status: Status::Timeout, text: String::new(), frames, method: "audio" };
    let data = match std::fs::read(path) {
        Ok(d) => d,
        Err(e) => {
            res.status = Status::Error(e.to_string());
            return res;
        }
    };
    let mut nes = match Nes::from_rom(&data) {
        Ok(n) => n,
        Err(e) => {
            res.status = Status::Error(e);
            return res;
        }
    };
    nes.enable_audio(48_000);
    let mut samples = Vec::new();
    for _ in 0..frames {
        nes.run_frame();
        nes.take_audio(&mut samples);
    }
    let rms: Vec<f64> = samples
        .chunks(4800)
        .map(|w| (w.iter().map(|s| (*s as f64).powi(2)).sum::<f64>() / w.len() as f64).sqrt())
        .collect();
    // Ignore the first 0.5 s: program start-up writes (e.g. the DMC DAC) cause a DC step
    // that the output high-pass turns into a short transient.
    let loud: Vec<usize> = (5..rms.len()).filter(|&i| rms[i] > 0.02).collect();
    if loud.len() < 2 {
        res.status = Status::Fail(2);
        res.text = "beeps not found".into();
        return res;
    }
    // First beep cluster and last beep cluster.
    let mut first_end = loud[0];
    while loud.contains(&(first_end + 1)) {
        first_end += 1;
    }
    // The closing beep: the next loud window at least 0.5 s after the opening beep
    // (a beep itself can contain short dips between its notes).
    let last_start = match loud.iter().copied().find(|&i| i > first_end + 5) {
        Some(i) => i,
        None => {
            res.status = Status::Fail(2);
            res.text = "closing beep not found".into();
            return res;
        }
    };
    let beep = rms[loud[0]..=first_end].iter().cloned().fold(0.0, f64::max);
    let mid = if last_start > first_end + 4 { &rms[first_end + 2..last_start - 1] } else { &[][..] };
    let residual = mid.iter().cloned().fold(0.0, f64::max);
    let ratio = residual / beep.max(1e-9);
    res.text = format!("beep RMS {beep:.4}, max residual RMS {residual:.4} ({:.1}% of beep)", ratio * 100.0);
    res.status = if !mid.is_empty() && ratio < 0.10 { Status::Pass } else { Status::Fail(1) };
    res
}

/// Holy Mapperel (https://github.com/pinobatch/holy-mapperel): the ROM detects the board,
/// tests PRG/CHR/WRAM/IRQ and prints the detected mapper number plus a 4-digit detailed
/// result ("0000" = everything as expected). The expected mapper comes from the file name
/// (e.g. `M4_P128K.nes`).
pub fn run_holy_mapperel(path: &Path, max_frames: u32) -> TestResult {
    let mut res = TestResult { path: path.to_path_buf(), status: Status::Timeout, text: String::new(), frames: 0, method: "holy" };
    let expected: Option<u32> = path
        .file_name()
        .and_then(|n| n.to_str())
        .and_then(|n| n.strip_prefix('M'))
        .map(|n| n.chars().take_while(|c| c.is_ascii_digit()).collect::<String>())
        .and_then(|d| d.parse().ok());
    let data = match std::fs::read(path) {
        Ok(d) => d,
        Err(e) => {
            res.status = Status::Error(e.to_string());
            return res;
        }
    };
    let mut nes = match Nes::from_rom(&data) {
        Ok(n) => n,
        Err(e) => {
            res.status = Status::Error(e);
            return res;
        }
    };
    for f in 1..=max_frames {
        nes.run_frame();
        res.frames = f;
        if f % 30 != 0 {
            continue;
        }
        let text = screen_text(&nes);
        let detail = text.lines().find_map(|l| {
            let i = l.find(": ")?;
            let d = l[i + 2..].trim();
            (d.len() == 4 && d.chars().all(|c| c.is_ascii_hexdigit())).then(|| d.to_string())
        });
        if let Some(d) = detail {
            let mapper: Option<u32> =
                text.lines().next().and_then(|l| l.split_whitespace().next()).and_then(|t| t.parse().ok());
            res.text = text.clone();
            res.status = if mapper == expected && d == "0000" { Status::Pass } else { Status::Fail(1) };
            break;
        }
    }
    res
}

/// Run a fixed number of frames and compare the CRC32 of the final frame.
/// Run a fixed number of frames, then compare the CRC32 of the final frame (the
/// palette indices, or with `ntsc` the RGBA output of the NTSC composite filter).
pub fn run_frame_crc_input(path: &Path, frames: u32, expected: u32, input: Option<&str>, ntsc: bool) -> TestResult {
    let script = input.map(parse_input).unwrap_or_default();
    let mut res =
        TestResult { path: path.to_path_buf(), status: Status::Timeout, text: String::new(), frames, method: "frame-crc" };
    let data = match std::fs::read(path) {
        Ok(d) => d,
        Err(e) => {
            res.status = Status::Error(e.to_string());
            return res;
        }
    };
    let mut nes = match Nes::from_rom(&data) {
        Ok(n) => n,
        Err(e) => {
            res.status = Status::Error(e);
            return res;
        }
    };
    prepare_devices(&mut nes, &script);
    for f in 0..frames {
        apply_input(&mut nes, &script, f);
        nes.run_frame();
    }
    let crc = if ntsc { ntsc_frame_crc(&nes) } else { frame_crc(&nes) };
    res.text = format!("frame crc {crc:08X}, expected {expected:08X}");
    res.status = if crc == expected { Status::Pass } else { Status::Fail(1) };
    res
}

pub fn ntsc_frame_crc(nes: &Nes) -> u32 {
    let mut rgba = Vec::new();
    nes_core::ntsc::NtscFilter::new().render(nes.frame_buffer(), nes.ppu.ntsc_line_phases(), &mut rgba);
    let mut c = nes_cart::rom::Crc32::new();
    c.update(&rgba);
    c.finish()
}

pub fn frame_crc(nes: &Nes) -> u32 {
    let mut c = nes_cart::rom::Crc32::new();
    for &px in nes.frame_buffer() {
        c.update(&px.to_le_bytes());
    }
    c.finish()
}

pub fn save_png(nes: &Nes, path: &str) -> std::io::Result<()> {
    let pal = palette::ntsc_palette();
    let mut rgb = Vec::with_capacity(WIDTH * HEIGHT * 3);
    for &c in nes.frame_buffer() {
        let v = pal[(c & 0x1FF) as usize];
        rgb.extend_from_slice(&[(v >> 16) as u8, (v >> 8) as u8, v as u8]);
    }
    std::fs::write(path, crate::png::encode_rgb(WIDTH as u32, HEIGHT as u32, &rgb))
}

/// One scripted input change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    /// Standard controller 1 buttons.
    Pad(u8),
    /// Arkanoid (Vaus) controller: port, knob position, fire button.
    Knob(usize, u8, bool),
}

/// Input script: "frame=VALUE;frame=VALUE". VALUE is either controller-1
/// buttons from A B S(elect) T(start) U D L R, or "K<port>:<knob>[F]" for an
/// Arkanoid controller (knob 0-255, F = fire held).
pub fn parse_input(script: &str) -> Vec<(u32, Input)> {
    let mut v = Vec::new();
    for part in script.split(';') {
        let mut it = part.splitn(2, '=');
        let f: u32 = match it.next().and_then(|s| s.trim().parse().ok()) {
            Some(f) => f,
            None => continue,
        };
        let value = it.next().unwrap_or("").trim();
        if let Some(knob) = value.strip_prefix('K') {
            let fire = knob.ends_with('F');
            let knob = knob.trim_end_matches('F');
            let mut kp = knob.splitn(2, ':');
            let port = kp.next().and_then(|s| s.parse().ok()).unwrap_or(0);
            let pos = kp.next().and_then(|s| s.parse().ok()).unwrap_or(0);
            v.push((f, Input::Knob(port, pos, fire)));
            continue;
        }
        let mut b = 0u8;
        for ch in value.chars() {
            b |= match ch.to_ascii_uppercase() {
                'A' => 0x01,
                'B' => 0x02,
                'S' => 0x04,
                'T' => 0x08,
                'U' => 0x10,
                'D' => 0x20,
                'L' => 0x40,
                'R' => 0x80,
                _ => 0,
            };
        }
        v.push((f, Input::Pad(b)));
    }
    v.sort_by_key(|x| x.0);
    v
}

/// Plug in the Arkanoid controller on every port the script turns its knob on.
pub fn prepare_devices(nes: &mut Nes, script: &[(u32, Input)]) {
    for &(_, i) in script {
        if let Input::Knob(port, ..) = i {
            nes.set_device(port, nes_core::InputDevice::Vaus);
        }
    }
}

/// Apply the latest scripted state of each device at `frame`.
pub fn apply_input(nes: &mut Nes, script: &[(u32, Input)], frame: u32) {
    let latest = |pick: &dyn Fn(Input) -> bool| script.iter().rev().find(|(sf, i)| *sf <= frame && pick(*i)).map(|x| x.1);
    if let Some(Input::Pad(b)) = latest(&|i| matches!(i, Input::Pad(_))) {
        nes.set_buttons(0, b);
    }
    for port in 0..2 {
        if let Some(Input::Knob(_, pos, fire)) = latest(&|i| matches!(i, Input::Knob(p, ..) if p == port)) {
            nes.set_vaus(port, pos, fire);
        }
    }
}

pub fn screenshot(rom: &Path, frames: u32, out: &str, input: Option<&str>) -> Result<(), String> {
    let data = std::fs::read(rom).map_err(|e| e.to_string())?;
    let mut nes = load_console(&data, rom)?;
    let script = input.map(parse_input).unwrap_or_default();
    prepare_devices(&mut nes, &script);
    for f in 0..frames {
        apply_input(&mut nes, &script, f);
        nes.run_frame();
    }
    save_png(&nes, out).map_err(|e| e.to_string())?;
    println!("saved {out} (jammed={})", nes.jammed);
    Ok(())
}

// ====================================================================== suites

pub struct SuiteEntry {
    pub group: String,
    pub path: PathBuf,
    pub frames: u32,
    /// "scored", "info" (ROM has no machine-checkable pass criteria) or
    /// "exclusive" (mutually exclusive hardware-revision variants; at most one can pass).
    pub category: &'static str,
    /// Expected CRC32 of the final frame, for tests whose on-screen result was verified
    /// visually and that cannot be graded from text.
    pub frame_crc: Option<u32>,
    /// Run with PAL timing (tag "pal").
    pub pal: bool,
    /// Holy Mapperel ROM: grade the on-screen mapper number and detailed result (tag "holy").
    pub holy: bool,
    /// blargg apu_mixer ROM: measure that the tone and its DMC inverse cancel (tag "mixer").
    pub mixer: bool,
    /// Tests that print values instead of a verdict: pass if the screen shows one of
    /// the results documented as correct in the test's source (tag "accept=A,B,...").
    pub accept: Vec<String>,
    /// volume_tests: compare relative channel levels with a hardware reference file
    /// (tag "volume=<file relative to the suite>").
    pub volume_ref: Option<PathBuf>,
    /// Scripted controller input "frame=BUTTONS;..." (tag "input=...").
    pub input: Option<String>,
    /// Frame CRC of the NTSC composite filter output instead of palette indices (tag "ntsc").
    pub ntsc: bool,
}

pub fn parse_suite(path: &Path) -> Vec<SuiteEntry> {
    let base = path.parent().unwrap_or(Path::new("."));
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let mut group = String::from("misc");
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(g) = line.strip_prefix('#') {
            group = g.trim().to_string();
            continue;
        }
        let mut parts = line.split_whitespace();
        let rel = parts.next().unwrap();
        let frames = parts.next().and_then(|s| s.parse().ok()).unwrap_or(3600);
        let mut category = "scored";
        let mut frame_crc = None;
        let mut pal = false;
        let mut holy = false;
        let mut mixer = false;
        let mut accept: Vec<String> = Vec::new();
        let mut volume_ref: Option<PathBuf> = None;
        let mut input: Option<String> = None;
        let mut ntsc = false;
        for tag in parts {
            match tag {
                "mixer" => mixer = true,
                t if t.starts_with("input=") => input = Some(t[6..].to_string()),
                "ntsc" => ntsc = true,
                t if t.starts_with("volume=") => volume_ref = Some(base.join(&t[7..])),
                t if t.starts_with("accept=") => accept = t[7..].split(',').map(|x| x.to_string()).collect(),
                "pal" => pal = true,
                "holy" => holy = true,
                "info" => category = "info",
                "exclusive" => category = "exclusive",
                t if t.starts_with("crc=") => frame_crc = u32::from_str_radix(&t[4..], 16).ok(),
                _ => {}
            }
        }
        out.push(SuiteEntry { group: group.clone(), path: base.join(rel), frames, category, frame_crc, pal, holy, mixer, accept, volume_ref, input, ntsc });
    }
    out
}

pub fn json_escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => {}
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 || (c as u32) > 0x7E => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o
}

pub fn run_suite(suite: &Path, json: Option<&str>, md: Option<&str>, filter: Option<&str>) -> ExitCode {
    let entries = parse_suite(suite);
    let base = suite.parent().unwrap_or(Path::new("."));
    let mut results = Vec::new();
    let mut pass = 0;
    let mut scored = 0;
    for e in &entries {
        if let Some(f) = filter {
            if !e.path.to_string_lossy().contains(f) && !e.group.contains(f) {
                continue;
            }
        }
        let r = if let Some(rf) = &e.volume_ref {
            run_volume_test(&e.path, e.frames, rf)
        } else if !e.accept.is_empty() {
            let mut r = run_test_rom_ex(&e.path, e.frames, None, e.pal);
            let shown = r.text.to_ascii_uppercase();
            r.status = if e.accept.iter().any(|a| shown.contains(&a.to_ascii_uppercase())) { Status::Pass } else { Status::Fail(1) };
            r.method = "accept";
            r
        } else if e.mixer {
            run_apu_mixer(&e.path, e.frames)
        } else if e.holy {
            run_holy_mapperel(&e.path, e.frames)
        } else {
            match e.frame_crc {
                Some(crc) => run_frame_crc_input(&e.path, e.frames, crc, e.input.as_deref(), e.ntsc),
                None => run_test_rom_input(&e.path, e.frames, None, e.pal, e.input.as_deref()),
            }
        };
        if e.category == "scored" {
            scored += 1;
            if r.passed() {
                pass += 1;
            }
        }
        println!("{} {}", r.summary_line(), if e.category != "scored" { e.category } else { "" });
        results.push((e.group.clone(), r, e.category));
    }
    println!("\n{pass}/{scored} scored tests passed ({} ROMs run)", results.len());

    if let Some(j) = json {
        let mut s = String::from("{\n  \"results\": [\n");
        for (i, (g, r, cat)) in results.iter().enumerate() {
            let rel = r.path.strip_prefix(base).unwrap_or(&r.path).to_string_lossy().replace('\\', "/");
            s.push_str(&format!(
                "    {{\"group\": \"{}\", \"category\": \"{}\", \"rom\": \"{}\", \"status\": \"{}\", \"passed\": {}, \"frames\": {}, \"method\": \"{}\", \"text\": \"{}\"}}{}\n",
                json_escape(g),
                cat,
                json_escape(&rel),
                r.status_str(),
                r.passed(),
                r.frames,
                r.method,
                json_escape(r.text.trim()),
                if i + 1 < results.len() { "," } else { "" }
            ));
        }
        s.push_str(&format!(
            "  ],\n  \"passed\": {pass},\n  \"scored\": {scored},\n  \"total_roms\": {}\n}}\n",
            results.len()
        ));
        let _ = std::fs::write(j, s);
    }
    if let Some(m) = md {
        let mut s = format!("# Test ROM results\n\n**{pass} / {scored} scored tests passed**\n\n");
        let mut cur = String::new();
        for (g, r, cat) in &results {
            if *g != cur {
                s.push_str(&format!("\n## {g}\n\n| ROM | Result |\n|---|---|\n"));
                cur = g.clone();
            }
            let rel = r.path.strip_prefix(base).unwrap_or(&r.path).to_string_lossy().replace('\\', "/");
            let verdict = if r.passed() { "PASS".to_string() } else { r.status_str() };
            let note = match *cat {
                "info" => " (informational, not scored)",
                "exclusive" => " (revision variant, not scored)",
                _ => "",
            };
            s.push_str(&format!("| `{rel}` | {verdict}{note} |\n"));
        }
        let _ = std::fs::write(m, s);
    }
    if pass == scored { ExitCode::SUCCESS } else { ExitCode::from(1) }
}

// ====================================================================== ROM scans

/// Options for `scan`.
pub struct ScanOptions<'a> {
    pub frames: u32,
    pub json: Option<&'a str>,
    /// Input script applied to every ROM, e.g. tapping Start to get past title screens.
    pub input: Option<&'a str>,
    /// Directory for a PNG of each ROM's last frame, named by its index in the listing.
    pub shots: Option<&'a str>,
}

struct ScanRow {
    name: String,
    mapper: i32,
    verdict: &'static str,
    detail: String,
}

/// Runs every ROM under `dir` (any file with a .nes extension or an iNES
/// header), several at a time, and reports which ones start and draw a picture.
pub fn scan_dir(dir: &Path, opts: &ScanOptions) -> ExitCode {
    use std::sync::{atomic::AtomicUsize, atomic::Ordering, Mutex};
    let mut files = Vec::new();
    collect_roms(dir, &mut files);
    files.sort();
    let script = opts.input.map(parse_input).unwrap_or_default();
    if let Some(d) = opts.shots {
        let _ = std::fs::create_dir_all(d);
    }
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).min(files.len().max(1));
    let next = AtomicUsize::new(0);
    let rows: Vec<Mutex<Option<ScanRow>>> = files.iter().map(|_| Mutex::new(None)).collect();
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= files.len() {
                    break;
                }
                let row = scan_one(dir, &files[i], i, &script, opts);
                *rows[i].lock().unwrap() = Some(row);
            });
        }
    });
    let mut lines = Vec::new();
    let (mut ok, mut unsupported, mut bad) = (0, 0, 0);
    for (i, row) in rows.into_iter().enumerate() {
        let Some(r) = row.into_inner().unwrap() else { continue };
        match r.verdict {
            "runs" => ok += 1,
            "unsupported" => unsupported += 1,
            "bad-rom" => bad += 1,
            _ => {}
        }
        println!("{i:03} {:<12} mapper={:<4} {}  {}", r.verdict, r.mapper, r.name, r.detail);
        lines.push(format!(
            "    {{\"index\": {i}, \"rom\": \"{}\", \"mapper\": {}, \"verdict\": \"{}\", \"detail\": \"{}\"}}",
            json_escape(&r.name),
            r.mapper,
            r.verdict,
            json_escape(&r.detail)
        ));
    }
    println!(
        "\n{} ROMs: {ok} run, {unsupported} unsupported mapper, {bad} bad image, {} other problems",
        files.len(),
        files.len() - ok - unsupported - bad
    );
    if let Some(j) = opts.json {
        let s = format!("{{\n  \"roms\": [\n{}\n  ]\n}}\n", lines.join(",\n"));
        let _ = std::fs::write(j, s);
    }
    ExitCode::SUCCESS
}

fn scan_one(dir: &Path, f: &Path, index: usize, script: &[(u32, Input)], opts: &ScanOptions) -> ScanRow {
    let name = f.strip_prefix(dir).unwrap_or(f).to_string_lossy().replace('\\', "/");
    let data = match std::fs::read(f) {
        Ok(d) => d,
        Err(e) => return ScanRow { name, mapper: -1, verdict: "bad-rom", detail: e.to_string() },
    };
    let mapper = if nes_core::is_disk_image(&data) { 20 } else { nes_cart::parse_rom(&data).map(|h| h.mapper as i32).unwrap_or(-1) };
    let mut nes = match load_console(&data, f) {
        Ok(n) => n,
        Err(e) => {
            let verdict = if e.contains("unsupported mapper") { "unsupported" } else { "bad-rom" };
            return ScanRow { name, mapper, verdict, detail: e };
        }
    };
    prepare_devices(&mut nes, script);
    let mut changes = 0;
    let mut prev: Vec<u16> = Vec::new();
    for i in 0..opts.frames {
        apply_input(&mut nes, script, i);
        nes.run_frame();
        if nes.jammed {
            break;
        }
        if i % 30 == 0 {
            let cur = nes.frame_buffer().to_vec();
            if cur != prev {
                changes += 1;
            }
            prev = cur;
        }
    }
    let mut seen = [false; 512];
    let mut colors = 0;
    for &c in nes.frame_buffer() {
        if !seen[c as usize & 0x1FF] {
            seen[c as usize & 0x1FF] = true;
            colors += 1;
        }
    }
    let verdict = if nes.jammed {
        "cpu-jam"
    } else if colors <= 1 {
        "blank-screen"
    } else {
        "runs"
    };
    if let Some(d) = opts.shots {
        let _ = save_png(&nes, &format!("{d}/{index:03}.png"));
    }
    ScanRow { name, mapper, verdict, detail: format!("colors={colors} screen_changes={changes} pc={:04X}", nes.pc) }
}

fn collect_roms(dir: &Path, out: &mut Vec<PathBuf>) {
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')) {
                continue;
            }
            if p.is_dir() {
                collect_roms(&p, out);
            } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("nes")) || has_ines_magic(&p) {
                out.push(p);
            }
        }
    }
}

/// iNES and NES 2.0 ROMs, and Famicom Disk System images.
fn has_ines_magic(p: &Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; 16];
    std::fs::File::open(p).and_then(|mut f| f.read_exact(&mut head)).is_ok()
        && (&head[..4] == b"NES\x1a" || nes_core::is_disk_image(&head))
}

/// Load a cartridge, or an FDS disk with the BIOS from `$NES_FDS_BIOS` or a
/// `disksys.rom` next to the image (or in a folder above it) or this program.
pub fn load_console(data: &[u8], rom: &Path) -> Result<Nes, String> {
    let mut nes = load_console_unnamed(data, rom)?;
    nes.apply_name_region(&rom.file_name().unwrap_or_default().to_string_lossy());
    Ok(nes)
}

fn load_console_unnamed(data: &[u8], rom: &Path) -> Result<Nes, String> {
    if !nes_core::is_disk_image(data) {
        return Nes::from_rom(data);
    }
    let mut candidates: Vec<std::path::PathBuf> = std::env::var_os("NES_FDS_BIOS").map(Into::into).into_iter().collect();
    candidates.extend(rom.ancestors().skip(1).take(4).map(|dir| dir.join("disksys.rom")));
    if let Some(dir) = std::env::current_exe().ok().as_deref().and_then(Path::parent) {
        candidates.push(dir.join("disksys.rom"));
    }
    let bios = candidates
        .iter()
        .find_map(|p| std::fs::read(p).ok())
        .ok_or("Famicom Disk System image: put the FDS BIOS (disksys.rom) next to it or set NES_FDS_BIOS")?;
    Nes::from_disk(data, &bios)
}
