//! Headless runner: nestest comparison, test-ROM grading, screenshots, batch scans.
//!
//! Exit codes: 0 the command did what it says (for tests: everything asked
//! for passed), 1 a test, an input file or a report failed, 2 the command
//! line itself is wrong and nothing was done.

mod accuracycoin;
mod args;
mod audio;
mod debug;
mod inputs;
mod json;
mod list;
mod png;
mod report;
mod scan;
mod script;
mod sha256;
mod statetest;
mod suite;
mod testrom;

use std::path::Path;
use std::process::ExitCode;

use args::Args;
use nes_core::Nes;
use script::Script;

const USAGE: &str = "usage:
  nes-headless run <rom> [--frames N] [--png out.png]          grade one test ROM
  nes-headless suite <list.txt> [--json F] [--md F] [--filter S] [--observe]
  nes-headless inventory <list.txt>...                         what the lists consist of
  nes-headless inputs <inputs.sha256>                          check the ROMs the lists use
  nes-headless nestest <nestest.nes> <nestest.log>
  nes-headless accuracycoin <AccuracyCoin.nes> <tests.tsv> [--json F] [--md F] [--png F] [--partial]
  nes-headless statetest <rom> <frames>                        save/load determinism
  nes-headless shot <rom> <frames> <out.png> [--ntsc] [--input SCRIPT] [--every N [--from F]]
  nes-headless scan <dir> [--frames N] [--input SCRIPT] [--shots DIR] [--json F]
  nes-headless audio <rom> <frames> [--input SCRIPT] [--wav out.wav]
  nes-headless info <rom> <frames>
  nes-headless info <rom> --trace STEPS [--until-pc HEX]
  nes-headless trace <rom> <frames> [--last N] [--input SCRIPT]
SCRIPT: frame=BUTTONS;... with buttons from ABSTUDLR (S = Select, T = Start),
        or K<port>:<0-255>[F] for an Arkanoid paddle, e.g. \"60=T;66=;120=A\"
--observe allows a run without scored tests, --partial a table with only some
of AccuracyCoin's tests; neither can report itself as a passed test list.";

/// Load a game file (cartridge, or disk image with the FDS BIOS).
pub fn open(path: &Path) -> Result<Nes, String> {
    let data = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    nes_core::load_game_at(path, &data).map_err(|e| format!("{}: {e}", path.display()))
}

/// A command whose arguments are all checked. An error from it is a failure (exit code 1).
type Job = Box<dyn FnOnce() -> Result<(), String>>;

/// Check the command line. An error from here is a usage error (exit code 2).
fn plan(command: &str, rest: &[String]) -> Result<Job, String> {
    Ok(match command {
        "run" => {
            let a = Args::parse(rest, &["rom"], &["--frames", "--png"], &[])?;
            let frames = a.positive("--frames")?.unwrap_or(3600);
            Box::new(move || run_one(Path::new(a.word("rom")), frames, a.option("--png")))
        }
        "suite" => {
            let a = Args::parse(rest, &["list.txt"], &["--json", "--md", "--filter"], &["--observe"])?;
            Box::new(move || {
                let options = suite::SuiteOptions {
                    json: a.option("--json"),
                    md: a.option("--md"),
                    filter: a.option("--filter"),
                    observe: a.has("--observe"),
                };
                suite::run(Path::new(a.word("list.txt")), &options)
            })
        }
        "inventory" => {
            let a = Args::parse(rest, &["list.txt..."], &[], &[])?;
            Box::new(move || inputs::inventory(&a.words("list.txt...")))
        }
        "inputs" => {
            let a = Args::parse(rest, &["inputs.sha256"], &[], &[])?;
            Box::new(move || inputs::check(Path::new(a.word("inputs.sha256"))))
        }
        "nestest" => {
            let a = Args::parse(rest, &["nestest.nes", "nestest.log"], &[], &[])?;
            Box::new(move || {
                let log = a.word("nestest.log");
                let nes = open(Path::new(a.word("nestest.nes")))?;
                debug::nestest(nes, &std::fs::read_to_string(log).map_err(|e| format!("{log}: {e}"))?)
            })
        }
        "accuracycoin" => {
            let a =
                Args::parse(rest, &["AccuracyCoin.nes", "tests.tsv"], &["--json", "--md", "--png"], &["--partial"])?;
            Box::new(move || {
                let options = accuracycoin::Options {
                    json: a.option("--json"),
                    md: a.option("--md"),
                    png: a.option("--png"),
                    partial: a.has("--partial"),
                };
                accuracycoin::run(Path::new(a.word("AccuracyCoin.nes")), Path::new(a.word("tests.tsv")), &options)
            })
        }
        "statetest" => {
            let a = Args::parse(rest, &["rom", "frames"], &[], &[])?;
            let frames = a.frames()?;
            Box::new(move || statetest::run(a.word("rom"), frames))
        }
        "shot" => {
            let a = Args::parse(rest, &["rom", "frames", "out.png"], &["--input", "--every", "--from"], &["--ntsc"])?;
            let frames = a.frames()?;
            let script = a.script(frames)?;
            let every = a.positive("--every")?;
            let from: Option<u32> = a.number("--from")?;
            match (every, from) {
                (None, Some(_)) => return Err("--from only works together with --every".into()),
                (_, Some(from)) if from >= frames => {
                    return Err(format!("--from {from} comes after the last frame ({})", frames - 1));
                }
                _ => {}
            }
            let pictures = every.map(|every| (from.unwrap_or(0), every));
            Box::new(move || {
                shot(Path::new(a.word("rom")), frames, a.word("out.png"), &script, a.has("--ntsc"), pictures)
            })
        }
        "scan" => {
            let a = Args::parse(rest, &["dir"], &["--frames", "--input", "--shots", "--json"], &[])?;
            let frames = a.positive("--frames")?.unwrap_or(600);
            let input = a.script(frames)?;
            Box::new(move || {
                let options =
                    scan::ScanOptions { frames, json: a.option("--json"), input, shots: a.option("--shots") };
                scan::run(Path::new(a.word("dir")), &options)
            })
        }
        "audio" => {
            let a = Args::parse(rest, &["rom", "frames"], &["--input", "--wav"], &[])?;
            let frames = a.frames()?;
            let script = a.script(frames)?;
            Box::new(move || record(Path::new(a.word("rom")), frames, &script, a.option("--wav")))
        }
        "info" if rest.iter().any(|word| word == "--trace") => {
            let a = Args::parse(rest, &["rom"], &["--trace", "--until-pc"], &[])?;
            let steps = a.positive("--trace")?.unwrap_or(0);
            let until = a
                .option("--until-pc")
                .map(|text| {
                    args::hex_number(text, 4).ok_or(format!("--until-pc: \"{text}\" is not an address (4 hex digits)"))
                })
                .transpose()?;
            Box::new(move || {
                debug::info_trace(open(Path::new(a.word("rom")))?, steps, until.map(|pc| pc as u16));
                Ok(())
            })
        }
        "info" => {
            let a = Args::parse(rest, &["rom", "frames"], &[], &[])?;
            let frames = a.frames()?;
            Box::new(move || {
                debug::info(open(Path::new(a.word("rom")))?, frames);
                Ok(())
            })
        }
        "trace" => {
            let a = Args::parse(rest, &["rom", "frames"], &["--last", "--input"], &[])?;
            let frames = a.frames()?;
            let script = a.script(frames)?;
            let keep = a.positive("--last")?.unwrap_or(64);
            if keep > debug::TRACE_LIMIT {
                return Err(format!("--last can be at most {}", debug::TRACE_LIMIT));
            }
            Box::new(move || {
                debug::trace(open(Path::new(a.word("rom")))?, u64::from(frames), keep, &script);
                Ok(())
            })
        }
        _ => return Err(format!("unknown command \"{command}\"")),
    })
}

fn main() -> ExitCode {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let Some((command, rest)) = words.split_first() else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    if matches!(command.as_str(), "help" | "--help" | "-h") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    match plan(command, rest) {
        Err(e) => {
            eprintln!("{e}\n(nes-headless --help lists the commands)");
            ExitCode::from(2)
        }
        Ok(job) => match job() {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{e}");
                ExitCode::from(1)
            }
        },
    }
}

fn run_one(rom: &Path, frames: u32, png: Option<&str>) -> Result<(), String> {
    let [picture] = report::prepare([png], &[rom])?;
    let (r, nes) = testrom::run(rom, frames, false, &Script::default());
    println!("{}", r.summary_line());
    if !r.text.trim().is_empty() {
        println!("---- text ----\n{}", r.text.trim_end());
    }
    if let Some(nes) = &nes {
        report::write(picture, || png::picture(nes, false))?;
    }
    if r.passed() {
        Ok(())
    } else {
        Err(format!("{}: {}", rom.display(), r.status_str()))
    }
}

/// One picture after `frames` frames, or with `sequence` (first frame, step)
/// a series: out-00000.png, out-00002.png, ...
fn shot(
    rom: &Path,
    frames: u32,
    out: &str,
    script: &Script,
    ntsc: bool,
    sequence: Option<(u32, u32)>,
) -> Result<(), String> {
    let Some((from, every)) = sequence else {
        let [picture] = report::prepare([Some(out)], &[rom])?;
        let mut nes = open(rom)?;
        script.play(&mut nes, frames);
        report::write(picture, || png::picture(&nes, ntsc))?;
        println!("saved {out} (jammed={})", nes.jammed);
        return Ok(());
    };
    let stem = out.strip_suffix(".png").unwrap_or(out);
    let path = |frame: u32| format!("{stem}-{frame:05}.png");
    // None of the pictures of an earlier series may pass for one of this.
    let mut pictures = Vec::new();
    for frame in (from..frames).step_by(every as usize) {
        let [picture] = report::prepare([Some(&path(frame))], &[rom])?;
        pictures.push((frame, picture));
    }
    let mut pictures = pictures.into_iter().peekable();
    let mut nes = open(rom)?;
    script.connect_devices(&mut nes);
    for frame in 0..frames {
        script.apply(&mut nes, frame);
        nes.run_frame();
        if let Some((_, picture)) = pictures.next_if(|(at, _)| *at == frame) {
            report::write(picture, || png::picture(&nes, ntsc))?;
        }
    }
    Ok(())
}

/// `audio`: print the loudness of the run, and save it with `--wav`.
fn record(rom: &Path, frames: u32, script: &Script, wav: Option<&str>) -> Result<(), String> {
    let [recording] = report::prepare([wav], &[rom])?;
    let measure = |out: Option<&Path>| audio::command(rom, frames, script, out.and_then(Path::to_str));
    let code = match recording {
        Some(recording) => recording.write_with(|part| measure(Some(part)))?,
        None => measure(None),
    };
    if code == ExitCode::SUCCESS {
        Ok(())
    } else {
        Err(format!("{}: nothing was recorded", rom.display()))
    }
}
