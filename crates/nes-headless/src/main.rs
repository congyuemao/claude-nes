//! Headless runner: nestest comparison, test-ROM grading, screenshots, batch scans.

mod accuracycoin;
mod audio;
mod debug;
mod json;
mod png;
mod scan;
mod script;
mod statetest;
mod suite;
mod testrom;

use std::path::Path;
use std::process::ExitCode;

use nes_core::Nes;
use script::Script;

const USAGE: &str = "usage:
  nes-headless run <rom> [--frames N] [--png out.png]          grade one test ROM
  nes-headless suite <suite.txt> [--json F] [--md F] [--filter S]
  nes-headless nestest <nestest.nes> <nestest.log>
  nes-headless accuracycoin <AccuracyCoin.nes> <tests.tsv> [--json F] [--md F] [--png F]
  nes-headless statetest <rom> <frames>                        save/load determinism
  nes-headless shot <rom> <frames> <out.png> [--ntsc] [--input SCRIPT] [--every N [--from F]]
  nes-headless scan <dir> [--frames N] [--input SCRIPT] [--shots DIR] [--json F]
  nes-headless audio <rom> <frames> [--input SCRIPT] [--wav out.wav]
  nes-headless info <rom> <frames> [--trace STEPS [--until-pc HEX]]
  nes-headless trace <rom> <frames> [--last N] [--input SCRIPT]
SCRIPT: frame=BUTTONS;... with buttons from ABSTUDLR (S = Select, T = Start),
        or K<port>:<0-255>[F] for an Arkanoid paddle, e.g. \"60=T;66=;120=A\"";

/// Load a game file (cartridge, or disk image with the FDS BIOS).
pub fn open(path: &Path) -> Result<Nes, String> {
    let data = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    nes_core::load_game_at(path, &data).map_err(|e| format!("{}: {e}", path.display()))
}

struct Args(Vec<String>);

impl Args {
    fn flag(&self, name: &str) -> Option<&str> {
        let i = self.0.iter().position(|a| a == name)?;
        self.0.get(i + 1).map(String::as_str)
    }

    fn has(&self, name: &str) -> bool {
        self.0.iter().any(|a| a == name)
    }

    fn number<T: std::str::FromStr>(&self, name: &str, default: T) -> T {
        self.flag(name).and_then(|s| s.parse().ok()).unwrap_or(default)
    }

    fn script(&self) -> Script {
        Script::parse_or_empty(self.flag("--input"))
    }
}

fn usage() -> ExitCode {
    eprintln!("{USAGE}");
    ExitCode::from(2)
}

fn fail(e: impl std::fmt::Display) -> ExitCode {
    eprintln!("{e}");
    ExitCode::FAILURE
}

fn main() -> ExitCode {
    let args = Args(std::env::args().skip(1).collect());
    let positional: Vec<&str> = args.0.iter().map(String::as_str).collect();
    let rom = || Path::new(positional[1]);
    // `open` for the commands that take a game as their first argument.
    let game = || open(rom());
    match positional.as_slice() {
        ["run", _, ..] => {
            let frames = args.number("--frames", 3600);
            let (r, nes) = testrom::run(rom(), frames, false, &Script::default());
            if let (Some(out), Some(nes)) = (args.flag("--png"), &nes) {
                if let Err(e) = png::save(nes, out, false) {
                    eprintln!("{out}: {e}");
                }
            }
            println!("{}", r.summary_line());
            if !r.text.trim().is_empty() {
                println!("---- text ----\n{}", r.text.trim_end());
            }
            if r.passed() {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        ["suite", suite, ..] => suite::run(Path::new(suite), args.flag("--json"), args.flag("--md"), args.flag("--filter")),
        ["nestest", _, log, ..] => match (game(), std::fs::read_to_string(log)) {
            (Ok(nes), Ok(log)) => debug::nestest(nes, &log),
            (Err(e), _) => fail(e),
            (_, Err(e)) => fail(format!("{log}: {e}")),
        },
        ["accuracycoin", _, table, ..] => accuracycoin::run(
            rom(),
            Path::new(table),
            args.flag("--json"),
            args.flag("--md"),
            args.flag("--png"),
        ),
        ["statetest", path, frames] => match frames.parse::<u32>() {
            Ok(frames) if frames > 0 => statetest::run(path, frames).map_or_else(fail, |()| ExitCode::SUCCESS),
            _ => usage(),
        },
        ["shot", _, frames, out, ..] => {
            let mut nes = match game() {
                Ok(nes) => nes,
                Err(e) => return fail(e),
            };
            let frames = frames.parse().unwrap_or(60);
            let ntsc = args.has("--ntsc");
            if let Some(every) = args.flag("--every").and_then(|s| s.parse::<u32>().ok()).filter(|&n| n > 0) {
                // A frame sequence: out-00000.png, out-00002.png, ... from frame --from on.
                let from = args.number("--from", 0);
                let stem = out.strip_suffix(".png").unwrap_or(out);
                let script = args.script();
                script.connect_devices(&mut nes);
                for frame in 0..frames {
                    script.apply(&mut nes, frame);
                    nes.run_frame();
                    if frame >= from && (frame - from).is_multiple_of(every) {
                        let path = format!("{stem}-{frame:05}.png");
                        if let Err(e) = png::save(&nes, &path, ntsc) {
                            return fail(format!("{path}: {e}"));
                        }
                    }
                }
                return ExitCode::SUCCESS;
            }
            args.script().play(&mut nes, frames);
            match png::save(&nes, out, ntsc) {
                Ok(()) => {
                    println!("saved {out} (jammed={})", nes.jammed);
                    ExitCode::SUCCESS
                }
                Err(e) => fail(format!("{out}: {e}")),
            }
        }
        ["scan", dir, ..] => scan::run(
            Path::new(dir),
            &scan::ScanOptions {
                frames: args.number("--frames", 600),
                json: args.flag("--json"),
                input: args.script(),
                shots: args.flag("--shots"),
            },
        ),
        ["audio", _, frames, ..] => {
            audio::command(rom(), frames.parse().unwrap_or(600), &args.script(), args.flag("--wav"))
        }
        ["info", _, frames, ..] => match game() {
            Ok(nes) => match args.flag("--trace").and_then(|s| s.parse().ok()) {
                Some(steps) => {
                    let until = args.flag("--until-pc").and_then(|s| u16::from_str_radix(s, 16).ok());
                    debug::info_trace(nes, steps, until)
                }
                None => debug::info(nes, frames.parse().unwrap_or(60)),
            },
            Err(e) => fail(e),
        },
        ["trace", _, frames, ..] => match game() {
            Ok(nes) => debug::trace(nes, frames.parse().unwrap_or(60), args.number("--last", 64), &args.script()),
            Err(e) => fail(e),
        },
        _ => usage(),
    }
}
