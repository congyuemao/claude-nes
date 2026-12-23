//! AccuracyCoin (https://github.com/100thCoin/AccuracyCoin): press Start on the
//! menu to run all tests, wait until the result table is drawn, then read each
//! test's result byte. Result byte: 0 = not run, $FF = skipped, bit 0 set =
//! pass (other bits select which acceptable behavior), otherwise fail with an
//! error code.

use std::path::Path;
use std::process::ExitCode;

use crate::json;

/// Zero-page flags the ROM keeps while running everything.
const RUNNING_ALL: u16 = 0x35;
const TEST_TALLY: u16 = 0x37;
const PASS_TALLY: u16 = 0x38;

/// One line of the test table: suite, test name, result byte address.
struct Test {
    suite: String,
    name: String,
    addr: u16,
}

fn read_table(table: &Path) -> Result<Vec<Test>, String> {
    let text = std::fs::read_to_string(table).map_err(|e| format!("{}: {e}", table.display()))?;
    Ok(text
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            Some(Test {
                suite: f.first()?.to_string(),
                name: f.get(1)?.to_string(),
                addr: u16::from_str_radix(f.get(2)?, 16).ok()?,
            })
        })
        .collect())
}

pub fn run(rom: &Path, table: &Path, json_out: Option<&str>, md: Option<&str>, png: Option<&str>) -> ExitCode {
    let (mut nes, tests) = match crate::open(rom).and_then(|nes| Ok((nes, read_table(table)?))) {
        Ok(loaded) => loaded,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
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
    let mut rows = Vec::new();
    // "DRAW" informational entries store on page 3.
    for test in tests.iter().filter(|t| t.addr >= 0x400) {
        let v = nes.peek(test.addr);
        let passed = v != 0xFF && v & 1 == 1;
        let status = match v {
            0 => "NOT RUN".to_string(),
            0xFF => "SKIPPED".to_string(),
            v if v & 1 == 1 => "PASS".to_string(),
            v => format!("FAIL (error {:X})", v >> 2),
        };
        pass += usize::from(passed);
        println!("{:<10} {:<28} {:<40} {}", if passed { "PASS" } else { "-" }, test.suite, test.name, status);
        rows.push((test, status));
    }
    let total = rows.len();
    let (rom_pass, rom_total) = (nes.peek(PASS_TALLY), nes.peek(TEST_TALLY));
    println!("\nAccuracyCoin: {pass}/{total} passed (ROM's own tally: {rom_pass}/{rom_total})");
    if let Some(p) = png {
        let _ = crate::png::save(&nes, p, false);
    }
    if let Some(j) = json_out {
        let items: Vec<String> = rows
            .iter()
            .map(|(t, st)| {
                format!(
                    "    {{\"suite\": \"{}\", \"test\": \"{}\", \"status\": \"{}\", \"passed\": {}}}",
                    json::escape(&t.suite),
                    json::escape(&t.name),
                    json::escape(st),
                    st == "PASS"
                )
            })
            .collect();
        let s = format!(
            "{{\n  \"passed\": {pass},\n  \"total\": {total},\n  \"rom_tally_passed\": {rom_pass},\n  \"rom_tally_total\": {rom_total},\n  \"tests\": [\n{}\n  ]\n}}\n",
            items.join(",\n")
        );
        let _ = std::fs::write(j, s);
    }
    if let Some(m) = md {
        let mut s = format!("# AccuracyCoin results\n\n**{pass} / {total} passed**\n\n| Suite | Test | Result |\n|---|---|---|\n");
        for (t, st) in &rows {
            s.push_str(&format!("| {} | {} | {st} |\n", t.suite, t.name));
        }
        let _ = std::fs::write(m, s);
    }
    if pass == total && total > 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
