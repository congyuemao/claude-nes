//! Headless runner: nestest comparison, test-ROM grading, screenshots, batch scans.

mod png;
mod runner;

use std::process::ExitCode;

use nes_core::Nes;

fn usage() -> ExitCode {
    eprintln!(
        "usage:\n  nes-headless nestest <nestest.nes> <nestest.log>\n  nes-headless run <rom> [--frames N] [--png out.png]\n  nes-headless shot <rom> <frames> <out.png> [--input SCRIPT]\n  nes-headless suite <suite.txt> [--json out.json] [--md out.md]\n  nes-headless scan <dir> [--frames N] [--json out.json]"
    );
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        return usage();
    }
    match args[0].as_str() {
        "nestest" if args.len() >= 3 => nestest(&args[1], &args[2]),
        "run" if args.len() >= 2 => {
            let frames = flag_value(&args, "--frames").and_then(|s| s.parse().ok()).unwrap_or(3600);
            let png_out = flag_value(&args, "--png");
            let r = runner::run_test_rom(std::path::Path::new(&args[1]), frames, png_out.as_deref());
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
        "shot" if args.len() >= 4 => {
            let frames: u32 = args[2].parse().unwrap_or(60);
            let input = flag_value(&args, "--input");
            match runner::screenshot(std::path::Path::new(&args[1]), frames, &args[3], input.as_deref()) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("{e}");
                    ExitCode::from(1)
                }
            }
        }
        "suite" if args.len() >= 2 => runner::run_suite(
            std::path::Path::new(&args[1]),
            flag_value(&args, "--json").as_deref(),
            flag_value(&args, "--md").as_deref(),
            flag_value(&args, "--filter").as_deref(),
        ),
        "accuracycoin" if args.len() >= 3 => runner::run_accuracycoin(
            std::path::Path::new(&args[1]),
            std::path::Path::new(&args[2]),
            flag_value(&args, "--json").as_deref(),
            flag_value(&args, "--md").as_deref(),
            flag_value(&args, "--png").as_deref(),
        ),
        "info" if args.len() >= 3 => {
            let data = std::fs::read(&args[1]).expect("read rom");
            let mut nes = Nes::from_rom(&data).expect("load");
            let frames: u32 = args[2].parse().unwrap_or(60);
            if let Some(n) = flag_value(&args, "--trace").and_then(|s| s.parse::<u32>().ok()) {
                let mut last = Vec::new();
                for _ in 0..n {
                    let s = nes.cpu_state();
                    last.push(format!("{:04X} op={:02X} a={:02X} x={:02X} y={:02X} p={:02X} sp={:02X} cyc={} sl={} dot={}", s.pc, nes.peek(s.pc), s.a, s.x, s.y, s.p, s.sp, s.cycles, nes.ppu.scanline, nes.ppu.dot));
                    if last.len() > 60 { last.remove(0); }
                    nes.step();
                    let until = flag_value(&args, "--until-pc").and_then(|s| u16::from_str_radix(&s, 16).ok());
                    if until.map_or(nes.peek(nes.pc) == 0x00, |u| nes.pc == u) {
                        println!("stopped: pc={:04X} apu_irq={} cart_irq={} $4015={:02X}", nes.pc, nes.apu.irq(), nes.cart.irq(), nes.apu.peek_status());
                        break;
                    }
                }
                for l in &last { println!("{l}"); }
                return ExitCode::SUCCESS;
            }
            for f in 0..frames {
                nes.run_frame();
                if f % (frames / 10).max(1) == 0 || f + 1 == frames {
                    let (c, m, v, t) = nes.ppu.debug_regs();
                    let s = nes.cpu_state();
                    println!("frame {f:5} pc={:04X} a={:02X} x={:02X} y={:02X} p={:02X} sp={:02X} ctrl={c:02X} mask={m:02X} v={v:04X} t={t:04X} jam={}", s.pc, s.a, s.x, s.y, s.p, s.sp, nes.jammed);
                }
            }
            ExitCode::SUCCESS
        }
        "scan" if args.len() >= 2 => runner::scan_dir(
            std::path::Path::new(&args[1]),
            flag_value(&args, "--frames").and_then(|s| s.parse().ok()).unwrap_or(600),
            flag_value(&args, "--json").as_deref(),
        ),
        _ => usage(),
    }
}

fn flag_value(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
}

/// Run nestest from $C000 ("automation mode") and compare registers + cycle counts against
/// the reference log line by line.
fn nestest(rom: &str, log: &str) -> ExitCode {
    let data = std::fs::read(rom).expect("read rom");
    let log = std::fs::read_to_string(log).expect("read log");
    let mut nes = Nes::from_rom(&data).expect("load rom");
    nes.pc = 0xC000;
    let mut line_no = 0;
    for line in log.lines() {
        line_no += 1;
        let exp = match parse_nestest_line(line) {
            Some(e) => e,
            None => continue,
        };
        let s = nes.cpu_state();
        let got = (s.pc, s.a, s.x, s.y, s.p, s.sp, s.cycles);
        if got != exp {
            println!("MISMATCH at log line {line_no}:\n  expected PC:{:04X} A:{:02X} X:{:02X} Y:{:02X} P:{:02X} SP:{:02X} CYC:{}\n  got      PC:{:04X} A:{:02X} X:{:02X} Y:{:02X} P:{:02X} SP:{:02X} CYC:{}\n  line: {line}",
                exp.0, exp.1, exp.2, exp.3, exp.4, exp.5, exp.6, got.0, got.1, got.2, got.3, got.4, got.5, got.6);
            return ExitCode::from(1);
        }
        nes.step();
    }
    println!(
        "nestest: all {line_no} lines match (official+unofficial). $0002={:02X} $0003={:02X}",
        nes.peek(2),
        nes.peek(3)
    );
    ExitCode::SUCCESS
}

fn parse_nestest_line(line: &str) -> Option<(u16, u8, u8, u8, u8, u8, u64)> {
    if line.len() < 4 {
        return None;
    }
    let pc = u16::from_str_radix(&line[0..4], 16).ok()?;
    let field = |key: &str| -> Option<&str> {
        let i = line.find(key)? + key.len();
        let rest = &line[i..];
        let end = rest.find(' ').unwrap_or(rest.len());
        Some(&rest[..end])
    };
    let a = u8::from_str_radix(field("A:")?, 16).ok()?;
    let x = u8::from_str_radix(field("X:")?, 16).ok()?;
    let y = u8::from_str_radix(field("Y:")?, 16).ok()?;
    let p = u8::from_str_radix(field("P:")?, 16).ok()?;
    let sp = u8::from_str_radix(field("SP:")?, 16).ok()?;
    let cyc = field("CYC:")?.parse().ok()?;
    Some((pc, a, x, y, p, sp, cyc))
}
