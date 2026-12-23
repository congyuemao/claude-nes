//! Test suites: a text file with one ROM per line,
//! `<path relative to the file> [frames] [tags...]`, and `# group` headings.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::script::Script;
use crate::testrom::{self, TestResult};
use crate::{audio, json};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Scored,
    /// The ROM has no machine-checkable pass criteria (tag "info").
    Info,
    /// Mutually exclusive hardware-revision variants; at most one can pass (tag "exclusive").
    Exclusive,
}

impl Category {
    fn as_str(self) -> &'static str {
        match self {
            Category::Scored => "scored",
            Category::Info => "info",
            Category::Exclusive => "exclusive",
        }
    }
}

/// How a ROM's result is decided.
pub enum Grader {
    /// blargg's `$6000` protocol, or a verdict printed on screen.
    Text,
    /// The screen shows one of the results documented as correct in the
    /// test's source (tag "accept=A,B,...").
    Accept(Vec<String>),
    /// CRC32 of the final frame, for tests whose on-screen result was
    /// verified visually (tag "crc=XXXXXXXX", plus "ntsc" to checksum the
    /// NTSC filter's output instead of palette indices).
    FrameCrc { crc: u32, ntsc: bool },
    /// Holy Mapperel's board report (tag "holy").
    HolyMapperel,
    /// blargg apu_mixer: the tone and its DMC inverse cancel (tag "mixer").
    ApuMixer,
    /// blargg DMC waveform test (tag "dmc=<case>").
    Dmc(String),
    /// volume_tests: relative channel levels against a hardware reference
    /// file (tag "volume=<file relative to the suite>").
    Volume(PathBuf),
}

pub struct SuiteEntry {
    pub group: String,
    pub path: PathBuf,
    pub frames: u32,
    pub category: Category,
    pub grader: Grader,
    /// Run with PAL timing (tag "pal").
    pub pal: bool,
    /// Scripted input (tag "input=...", see `script`).
    pub input: Script,
}

pub fn parse(path: &Path) -> Result<Vec<SuiteEntry>, String> {
    let base = path.parent().unwrap_or(Path::new("."));
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut group = String::from("misc");
    let mut out = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if let Some(g) = line.strip_prefix('#') {
            group = g.trim().to_string();
            continue;
        }
        let mut parts = line.split_whitespace();
        let rel = parts.next().unwrap();
        let frames = parts.next().and_then(|s| s.parse().ok()).unwrap_or(3600);
        let mut entry = SuiteEntry {
            group: group.clone(),
            path: base.join(rel),
            frames,
            category: Category::Scored,
            grader: Grader::Text,
            pal: false,
            input: Script::default(),
        };
        let (mut crc, mut ntsc, mut holy, mut mixer, mut accept, mut volume) = (None, false, false, false, None, None);
        let mut dmc = None;
        for tag in parts {
            match tag.split_once('=') {
                Some(("input", script)) => entry.input = Script::parse(script),
                Some(("dmc", case)) => dmc = Some(case.to_owned()),
                Some(("volume", file)) => volume = Some(base.join(file)),
                Some(("accept", list)) => accept = Some(list.split(',').map(String::from).collect()),
                Some(("crc", hex)) => crc = u32::from_str_radix(hex, 16).ok(),
                _ => match tag {
                    "pal" => entry.pal = true,
                    "ntsc" => ntsc = true,
                    "holy" => holy = true,
                    "mixer" => mixer = true,
                    "info" => entry.category = Category::Info,
                    "exclusive" => entry.category = Category::Exclusive,
                    _ => {}
                },
            }
        }
        entry.grader = if let Some(case) = dmc {
            Grader::Dmc(case)
        } else if let Some(reference) = volume {
            Grader::Volume(reference)
        } else if let Some(results) = accept {
            Grader::Accept(results)
        } else if mixer {
            Grader::ApuMixer
        } else if holy {
            Grader::HolyMapperel
        } else if let Some(crc) = crc {
            Grader::FrameCrc { crc, ntsc }
        } else {
            Grader::Text
        };
        out.push(entry);
    }
    Ok(out)
}

fn grade(e: &SuiteEntry) -> TestResult {
    match &e.grader {
        Grader::Text => testrom::run(&e.path, e.frames, e.pal, &e.input).0,
        Grader::Accept(results) => testrom::run_accept(&e.path, e.frames, e.pal, &e.input, results),
        Grader::FrameCrc { crc, ntsc } => testrom::run_frame_crc(&e.path, e.frames, *crc, &e.input, *ntsc),
        Grader::HolyMapperel => testrom::run_holy_mapperel(&e.path, e.frames),
        Grader::Dmc(case) => audio::dmc::run(&e.path, e.frames, case, e.pal),
        Grader::ApuMixer => audio::run_apu_mixer(&e.path, e.frames),
        Grader::Volume(reference) => audio::run_volume_test(&e.path, e.frames, reference),
    }
}

/// Run every entry whose path or group contains `filter`; exit with failure
/// unless all scored tests pass. A list without any test is a mistake.
pub fn run(suite: &Path, json_out: Option<&str>, md: Option<&str>, filter: Option<&str>) -> ExitCode {
    let entries = match parse(suite) {
        Ok(entries) => entries,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    let base = suite.parent().unwrap_or(Path::new("."));
    let mut results = Vec::new();
    for e in &entries {
        if filter.is_some_and(|f| !e.path.to_string_lossy().contains(f) && !e.group.contains(f)) {
            continue;
        }
        let r = grade(e);
        let note = if e.category == Category::Scored { "" } else { e.category.as_str() };
        println!("{} {note}", r.summary_line());
        results.push((e, r));
    }
    let scored = results.iter().filter(|(e, _)| e.category == Category::Scored);
    let (pass, scored) = (scored.clone().filter(|(_, r)| r.passed()).count(), scored.count());
    println!("\n{pass}/{scored} scored tests passed ({} ROMs run)", results.len());

    let rel = |r: &TestResult| r.path.strip_prefix(base).unwrap_or(&r.path).to_string_lossy().replace('\\', "/");
    if let Some(j) = json_out {
        let rows: Vec<String> = results
            .iter()
            .map(|(e, r)| {
                format!(
                    "    {{\"group\": \"{}\", \"category\": \"{}\", \"rom\": \"{}\", \"status\": \"{}\", \"passed\": {}, \"frames\": {}, \"method\": \"{}\", \"text\": \"{}\"}}",
                    json::escape(&e.group),
                    e.category.as_str(),
                    json::escape(&rel(r)),
                    r.status_str(),
                    r.passed(),
                    r.frames,
                    r.method,
                    json::escape(r.text.trim()),
                )
            })
            .collect();
        let s = format!(
            "{{\n  \"results\": [\n{}\n  ],\n  \"passed\": {pass},\n  \"scored\": {scored},\n  \"total_roms\": {}\n}}\n",
            rows.join(",\n"),
            results.len()
        );
        let _ = std::fs::write(j, s);
    }
    if let Some(m) = md {
        let mut s = format!("# Test ROM results\n\n**{pass} / {scored} scored tests passed**\n\n");
        let mut group = "";
        for (e, r) in &results {
            if e.group != group {
                s.push_str(&format!("\n## {}\n\n| ROM | Result |\n|---|---|\n", e.group));
                group = &e.group;
            }
            let verdict = if r.passed() { "PASS".to_string() } else { r.status_str() };
            let note = match e.category {
                Category::Info => " (informational, not scored)",
                Category::Exclusive => " (revision variant, not scored)",
                Category::Scored => "",
            };
            s.push_str(&format!("| `{}` | {verdict}{note} |\n", rel(r)));
        }
        let _ = std::fs::write(m, s);
    }
    if pass == scored && !results.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}
