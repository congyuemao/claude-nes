//! AccuracyCoin (https://github.com/100thCoin/AccuracyCoin): press Start on the
//! menu to run all tests, wait until the result table is drawn, then read each
//! test's result byte. Result byte: 0 = not run, $FF = skipped, bit 0 set =
//! pass (other bits select which acceptable behavior), otherwise fail with an
//! error code.
//!
//! The result bytes only mean something for the ROM version the table was made
//! from, so the table names that ROM and how many tests it scores. Together
//! with the ROM's own count this keeps a shortened table, or another version,
//! from passing as the whole result.

use std::path::Path;

use nes_core::Nes;

use crate::args::{hex_number, whole_number};
use crate::{json, report, sha256};

/// Zero-page flags the ROM keeps while running everything.
const RUNNING_ALL: u16 = 0x35;
const TEST_TALLY: u16 = 0x37;
const PASS_TALLY: u16 = 0x38;

/// A full run takes about 4,250 frames.
const FRAME_LIMIT: u32 = 20_000;

/// One line of the test table: suite, test name, result byte address.
#[derive(Debug, PartialEq, Eq)]
struct Test {
    suite: String,
    name: String,
    addr: u16,
}

impl Test {
    /// Results on page 3 only draw what the console showed at power-on. The
    /// ROM doesn't count them either.
    fn scored(&self) -> bool {
        self.addr >= 0x400
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Table {
    /// From the line "# ROM SHA-256: ...".
    rom_sha256: Option<String>,
    /// From the line "# Scored tests: ...".
    scored: Option<usize>,
    tests: Vec<Test>,
}

/// Read the table; the error lists every line that is wrong. A `partial`
/// table may leave out the two header lines and score fewer tests.
fn read_table(text: &str, partial: bool) -> Result<Table, Vec<String>> {
    let mut table = Table::default();
    let mut mistakes = Vec::new();
    for (n, line) in text.lines().enumerate().map(|(i, line)| (i + 1, line.trim_end())) {
        if let Some(comment) = line.strip_prefix('#') {
            let (key, value) = comment.split_once(':').unwrap_or((comment, ""));
            match key.trim() {
                "ROM SHA-256" => {
                    let value = value.trim().to_ascii_lowercase();
                    if value.len() != 64 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
                        mistakes.push(format!("{n}: \"{value}\" is not a SHA-256"));
                    }
                    table.rom_sha256 = Some(value);
                }
                "Scored tests" => {
                    table.scored = whole_number(value.trim());
                    if table.scored.is_none() {
                        mistakes.push(format!("{n}: \"{}\" is not a number of tests", value.trim()));
                    }
                }
                _ => {}
            }
            continue;
        }
        if line.is_empty() {
            continue;
        }
        match parse_test(line) {
            Ok(test) => {
                if table.tests.iter().any(|t| t.scored() && t.addr == test.addr) {
                    mistakes.push(format!("{n}: address {:04X} is already used by another test", test.addr));
                }
                if table.tests.iter().any(|t| t.suite == test.suite && t.name == test.name) {
                    mistakes.push(format!("{n}: the test \"{}\" of {} is already in the table", test.name, test.suite));
                }
                table.tests.push(test);
            }
            Err(e) => mistakes.push(format!("{n}: {e}: \"{line}\"")),
        }
    }
    let scored = table.tests.iter().filter(|t| t.scored()).count();
    if scored == 0 {
        mistakes.push("0: there is no scored test in this table".into());
    }
    if !partial {
        if table.rom_sha256.is_none() {
            mistakes.push("0: the line \"# ROM SHA-256: ...\" is missing (--partial allows a table without it)".into());
        }
        match table.scored {
            None => mistakes.push("0: the line \"# Scored tests: ...\" is missing (--partial allows a table without it)".into()),
            Some(n) if n != scored => {
                mistakes.push(format!("0: the table says it has {n} scored tests, but has {scored}"));
            }
            _ => {}
        }
    }
    if mistakes.is_empty() {
        Ok(table)
    } else {
        Err(mistakes)
    }
}

fn parse_test(line: &str) -> Result<Test, String> {
    let fields: Vec<&str> = line.split('\t').collect();
    let &[suite, name, addr] = fields.as_slice() else {
        return Err("not suite, test name and address with tabs in between".into());
    };
    if suite.trim().is_empty() || name.trim().is_empty() {
        return Err("the suite or the test name is empty".into());
    }
    let addr = hex_number(addr, 4).ok_or("the address is not 4 hex digits")? as u16;
    // Results live on page 3 (not scored) and page 4.
    if !(0x300..0x500).contains(&addr) {
        return Err("the address is outside the ROM's result bytes ($0300-$04FF)".into());
    }
    Ok(Test { suite: suite.into(), name: name.into(), addr })
}

/// What the ROM showed at the end.
#[derive(Clone, Copy, Debug)]
struct Outcome {
    /// Frames until it reported that everything was finished.
    finished: Option<u32>,
    jammed: bool,
    /// Its own count: passed and run.
    passed: u8,
    total: u8,
}

/// Press Start and wait until the ROM has run everything and its own count,
/// which it makes afterwards while drawing the result table, stands still.
fn play(nes: &mut Nes) -> Outcome {
    let mut started = false;
    let mut count = (0, 0);
    let mut steady = 0;
    let mut finished = None;
    for f in 0..FRAME_LIMIT {
        nes.set_buttons(0, if (60..70).contains(&f) { nes_core::BUTTON_START } else { 0 });
        nes.run_frame();
        if nes.jammed {
            break;
        }
        let running = nes.peek(RUNNING_ALL) != 0;
        started |= running;
        let now = (nes.peek(PASS_TALLY), nes.peek(TEST_TALLY));
        steady = if started && !running && now.1 != 0 && now == count { steady + 1 } else { 0 };
        count = now;
        if steady >= 60 {
            finished = Some(f + 1);
            break;
        }
    }
    Outcome { finished, jammed: nes.jammed, passed: count.0, total: count.1 }
}

fn describe(result: u8) -> String {
    match result {
        0 => "NOT RUN".into(),
        0xFF => "SKIPPED".into(),
        v if v & 1 == 1 => "PASS".into(),
        v => format!("FAIL (error {:X})", v >> 2),
    }
}

/// Everything that keeps this from being a pass. The full table has to agree
/// with the ROM's own count exactly, a part of it at least has to fit in.
fn problems(outcome: &Outcome, passed: usize, total: usize, partial: bool) -> Vec<String> {
    let mut out = Vec::new();
    if outcome.jammed {
        out.push("the console locked up".into());
    } else if outcome.finished.is_none() {
        out.push(format!("the ROM did not report the end of its tests within {FRAME_LIMIT} frames"));
    }
    if passed != total || total == 0 {
        out.push(format!("{} of {total} tests did not pass", total - passed));
    }
    let (rom_passed, rom_total) = (usize::from(outcome.passed), usize::from(outcome.total));
    let agrees = if partial {
        passed <= rom_passed && total - passed <= rom_total.saturating_sub(rom_passed)
    } else {
        (passed, total) == (rom_passed, rom_total)
    };
    if !agrees {
        out.push(format!("the ROM counted {rom_passed}/{rom_total}, which does not fit {passed}/{total}"));
    }
    out
}

pub struct Options<'a> {
    pub json: Option<&'a str>,
    pub md: Option<&'a str>,
    pub png: Option<&'a str>,
    /// The table is meant to have only some of the ROM's tests.
    pub partial: bool,
}

pub fn run(rom: &Path, table_path: &Path, opts: &Options) -> Result<(), String> {
    let [json_out, md_out, png_out] = report::prepare([opts.json, opts.md, opts.png], &[rom, table_path])?;
    let text = std::fs::read_to_string(table_path).map_err(|e| format!("{}: {e}", table_path.display()))?;
    let table = read_table(&text, opts.partial).map_err(|mistakes| {
        let lines: Vec<String> =
            mistakes.iter().map(|m| format!("{}:{}", table_path.display(), m.trim_start_matches("0:"))).collect();
        lines.join("\n")
    })?;
    let data = std::fs::read(rom).map_err(|e| format!("{}: {e}", rom.display()))?;
    let rom_sha256 = sha256::hex(&data);
    if let Some(wanted) = table.rom_sha256.as_ref().filter(|&wanted| *wanted != rom_sha256) {
        return Err(format!(
            "{}: this is not the version the table belongs to\n  table: SHA-256 {wanted}\n  ROM:   SHA-256 {rom_sha256}",
            rom.display()
        ));
    }
    let mut nes = nes_core::load_game_at(rom, &data).map_err(|e| format!("{}: {e}", rom.display()))?;
    let outcome = play(&mut nes);
    if let Some(frames) = outcome.finished {
        println!("all tests finished after {frames} frames");
    }

    let rows: Vec<(&Test, u8, String)> = table
        .tests
        .iter()
        .filter(|t| t.scored())
        .map(|t| (t, nes.peek(t.addr), describe(nes.peek(t.addr))))
        .collect();
    let total = rows.len();
    let passed = rows.iter().filter(|(_, _, status)| status == "PASS").count();
    for (test, _, status) in &rows {
        let mark = if status == "PASS" { "PASS" } else { "-" };
        println!("{mark:<10} {:<28} {:<40} {status}", test.suite, test.name);
    }
    let problems = problems(&outcome, passed, total, opts.partial);
    let verdict = match (problems.is_empty(), opts.partial) {
        (false, _) => "FAILED",
        (true, false) => "PASSED",
        (true, true) => "PARTIAL",
    };
    let headline = if opts.partial {
        format!("PARTIAL table, not an AccuracyCoin result: {passed}/{total} of the chosen tests passed")
    } else {
        format!("AccuracyCoin: {passed}/{total} passed")
    };
    println!("\n{headline} (ROM's own tally: {}/{})", outcome.passed, outcome.total);

    let png_written = report::write(png_out, || crate::png::picture(&nes, false));
    let json_written = report::write(json_out, || {
        let items: Vec<String> = rows
            .iter()
            .map(|(t, value, status)| {
                format!(
                    "    {{\"suite\": \"{}\", \"test\": \"{}\", \"address\": \"{:04X}\", \"value\": {value}, \"status\": \"{}\", \"passed\": {}}}",
                    json::escape(&t.suite),
                    json::escape(&t.name),
                    t.addr,
                    json::escape(status),
                    status == "PASS"
                )
            })
            .collect();
        // Other names for the totals of a partial table, so that nothing
        // that reads the full result can take one for it.
        let part = if opts.partial { "partial_" } else { "" };
        let problems: Vec<String> = problems.iter().map(|p| format!("\"{}\"", json::escape(p))).collect();
        format!(
            "{{\n  \"tool\": \"nes-headless\",\n  \"version\": \"{}\",\n  \"rom_sha256\": \"{rom_sha256}\",\n  \"table_sha256\": \"{}\",\n  \"partial\": {},\n  \"verdict\": \"{verdict}\",\n  \"problems\": [{}],\n  \"finished\": {},\n  \"frames\": {},\n  \"{part}passed\": {passed},\n  \"{part}total\": {total},\n  \"rom_tally_passed\": {},\n  \"rom_tally_total\": {},\n  \"tests\": [\n{}\n  ]\n}}\n",
            env!("CARGO_PKG_VERSION"),
            sha256::hex(text.as_bytes()),
            opts.partial,
            problems.join(", "),
            outcome.finished.is_some(),
            outcome.finished.map_or("null".into(), |f| f.to_string()),
            outcome.passed,
            outcome.total,
            items.join(",\n")
        )
        .into_bytes()
    });
    let md_written = report::write(md_out, || {
        let title = if opts.partial { "AccuracyCoin, part of the tests" } else { "AccuracyCoin results" };
        let mut s = format!("# {title}\n\n**{headline}**\n\n- {verdict}\n");
        for p in &problems {
            s.push_str(&format!("- {p}\n"));
        }
        s.push_str("\n| Suite | Test | Result |\n|---|---|---|\n");
        for (t, _, status) in &rows {
            s.push_str(&format!("| {} | {} | {status} |\n", t.suite, t.name));
        }
        s.into_bytes()
    });
    png_written?;
    json_written?;
    md_written?;
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str = "00112233445566778899aabbccddeeff00112233445566778899AABBCCDDEEFF";

    fn table(scored: usize, rows: &str) -> String {
        format!("# a comment\n# ROM SHA-256: {HASH}\n# Scored tests: {scored}\n\n{rows}")
    }

    #[test]
    fn a_complete_table() {
        let t = read_table(&table(2, "A\tone\t0400\nA\ttwo\t04fF\nB\tdraw\t03FF\nB\tdraw 2\t03FF\n"), false).unwrap();
        assert_eq!(t.rom_sha256.as_deref(), Some(HASH.to_lowercase().as_str()));
        assert_eq!((t.scored, t.tests.len()), (Some(2), 4));
        assert_eq!(t.tests[1], Test { suite: "A".into(), name: "two".into(), addr: 0x4FF });
    }

    #[test]
    fn every_bad_line_is_reported() {
        let good = "A\tone\t0400\n";
        for (rows, hint) in [
            ("bad line", "with tabs"),
            ("A\ttwo", "with tabs"),
            ("A\ttwo\t0401\tx", "with tabs"),
            ("\ttwo\t0401", "empty"),
            ("A\t \t0401", "empty"),
            ("A\ttwo\t401", "4 hex digits"),
            ("A\ttwo\t04G1", "4 hex digits"),
            ("A\ttwo\t+401", "4 hex digits"),
            ("A\ttwo\t0500", "outside"),
            ("A\ttwo\t0035", "outside"),
            ("A\ttwo\t0400", "already used"),
            ("A\tone\t0401", "already in the table"),
        ] {
            // The number in the header fits whatever the line would count as.
            let e = (1..=2).map(|n| read_table(&table(n, &format!("{good}{rows}\n")), false).unwrap_err()).min_by_key(Vec::len);
            let e = e.unwrap();
            assert!(e.len() == 1 && e[0].starts_with("6: ") && e[0].contains(hint), "{rows}: {e:?}");
        }
        assert_eq!(read_table(&table(1, "x\ny\nA\tone\t0400\nz\n"), false).unwrap_err().len(), 3);
    }

    #[test]
    fn a_full_table_names_its_rom_and_its_size() {
        let rows = "A\tone\t0400\nA\ttwo\t0401\n";
        for (text, hint) in [
            (rows.to_string(), "ROM SHA-256"),
            (format!("# ROM SHA-256: {HASH}\n{rows}"), "Scored tests"),
            (format!("# Scored tests: 2\n{rows}"), "ROM SHA-256"),
            (table(3, rows), "says it has 3 scored tests, but has 2"),
            (table(1, rows), "says it has 1 scored tests, but has 2"),
            (table(0, "A\tdraw\t03FF\n"), "no scored test"),
            (table(0, ""), "no scored test"),
            (table(2, rows).replace("0011", "xx"), "not a SHA-256"),
            (table(2, rows).replace("tests: 2", "tests: two"), "not a number"),
        ] {
            let e = read_table(&text, false).unwrap_err();
            assert!(e.iter().any(|m| m.contains(hint)), "{hint}: {e:?}");
        }
        // A deliberate part of the table may be shorter, but not garbled or empty.
        assert!(read_table(rows, true).is_ok());
        assert!(read_table(&table(147, rows), true).is_ok());
        assert!(read_table("A\tone\n", true).is_err());
        assert!(read_table("", true).is_err());
    }

    #[test]
    fn a_pass_needs_the_end_the_results_and_the_roms_own_count() {
        let good = Outcome { finished: Some(4245), jammed: false, passed: 147, total: 147 };
        assert!(problems(&good, 147, 147, false).is_empty());
        for (outcome, passed, total, hint) in [
            (Outcome { finished: None, ..good }, 147, 147, "did not report the end"),
            (Outcome { jammed: true, ..good }, 147, 147, "locked up"),
            (Outcome { passed: 146, ..good }, 147, 147, "counted 146/147"),
            (Outcome { total: 148, ..good }, 147, 147, "counted 147/148"),
            (good, 146, 147, "1 of 147"),
            (good, 146, 146, "counted 147/147"),
            (good, 0, 0, "0 of 0"),
        ] {
            let found = problems(&outcome, passed, total, false).join("\n");
            assert!(found.contains(hint), "{hint}: {found}");
        }
    }

    #[test]
    fn a_partial_table_must_fit_into_the_roms_count() {
        let rom = Outcome { finished: Some(4245), jammed: false, passed: 145, total: 147 };
        assert!(problems(&rom, 3, 3, true).is_empty());
        assert!(problems(&rom, 146, 146, true)[0].contains("does not fit"));
        // Three failures, but the ROM saw only two.
        assert_eq!(problems(&rom, 0, 3, true).len(), 2);
        assert!(!problems(&Outcome { finished: None, ..rom }, 3, 3, true).is_empty());
        assert!(!problems(&rom, 0, 0, true).is_empty());
    }

    #[test]
    fn result_bytes() {
        let got: Vec<String> = [0, 1, 2, 5, 0x0A, 0xFE, 0xFF].map(describe).into();
        assert_eq!(got, ["NOT RUN", "PASS", "FAIL (error 0)", "PASS", "FAIL (error 2)", "FAIL (error 3F)", "SKIPPED"]);
    }

    #[test]
    fn the_real_table_is_complete() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/accuracycoin_tests.tsv");
        let table = read_table(&std::fs::read_to_string(path).unwrap(), false).unwrap();
        assert_eq!((table.scored, table.tests.len()), (Some(147), 152));
    }
}
