//! Headless runner: nestest comparison, test-ROM grading, screenshots, batch scans.

mod png;
mod runner;
mod shot;
mod statetest;

use std::process::ExitCode;

use nes_core::Nes;

fn usage() -> ExitCode {
    eprintln!(
        "usage:\n  nes-headless statetest <rom> <frames>\n  nes-headless nestest <nestest.nes> <nestest.log>\n  nes-headless run <rom> [--frames N] [--png out.png]\n  nes-headless shot <rom> <frames> <out.png> [--ntsc] [--input SCRIPT]\n  nes-headless suite <suite.txt> [--json out.json] [--md out.md]\n  nes-headless scan <dir> [--frames N] [--input SCRIPT] [--shots DIR] [--json out.json]"
    );
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        return usage();
    }
    match args[0].as_str() {
        "statetest" if args.len() == 3 => {
            let Ok(frames) = args[2].parse::<u32>() else {
                return usage();
            };
            if frames == 0 {
                return usage();
            }
            match statetest::run(&args[1], frames) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("{e}");
                    ExitCode::FAILURE
                }
            }
        }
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
            let shot = if args[4..].iter().any(|arg| arg == "--ntsc") {
                shot::ntsc_screenshot
            } else {
                runner::screenshot
            };
            match shot(std::path::Path::new(&args[1]), frames, &args[3], input.as_deref()) {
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
        "audio" if args.len() >= 3 => {
            // Record audio (48 kHz mono) and print RMS per 100 ms window; optional WAV dump.
            let data = std::fs::read(&args[1]).expect("read rom");
            let mut nes = runner::load_console(&data, std::path::Path::new(&args[1])).expect("load");
            let frames: u32 = args[2].parse().unwrap_or(600);
            nes.enable_audio(48_000);
            let mut samples = Vec::new();
            for _ in 0..frames {
                nes.run_frame();
                nes.take_audio(&mut samples);
            }
            let win = 4800;
            let mut line = String::new();
            let (mut peak, mut max_step, mut sum) = (0f32, 0f32, 0f64);
            for (i, w) in samples.chunks(win).enumerate() {
                let rms = (w.iter().map(|s| (*s as f64) * (*s as f64)).sum::<f64>() / w.len() as f64).sqrt();
                line.push_str(&format!("{:.3} ", rms));
                if (i + 1) % 10 == 0 {
                    println!("{:>5.1}s  {}", (i + 1) as f32 / 10.0, line.trim_end());
                    line.clear();
                }
            }
            if !line.is_empty() {
                println!("  end  {}", line.trim_end());
            }
            for (i, s) in samples.iter().enumerate() {
                peak = peak.max(s.abs());
                sum += *s as f64;
                if i > 0 {
                    max_step = max_step.max((s - samples[i - 1]).abs());
                }
            }
            println!(
                "samples={} peak={:.3} dc={:.4} max_step={:.3}",
                samples.len(),
                peak,
                sum / samples.len().max(1) as f64,
                max_step
            );
            if let Some(out) = flag_value(&args, "--wav") {
                let mut w = Vec::with_capacity(44 + samples.len() * 2);
                let len = (samples.len() * 2) as u32;
                w.extend_from_slice(b"RIFF");
                w.extend_from_slice(&(36 + len).to_le_bytes());
                w.extend_from_slice(b"WAVEfmt ");
                w.extend_from_slice(&16u32.to_le_bytes());
                w.extend_from_slice(&1u16.to_le_bytes());
                w.extend_from_slice(&1u16.to_le_bytes());
                w.extend_from_slice(&48_000u32.to_le_bytes());
                w.extend_from_slice(&96_000u32.to_le_bytes());
                w.extend_from_slice(&2u16.to_le_bytes());
                w.extend_from_slice(&16u16.to_le_bytes());
                w.extend_from_slice(b"data");
                w.extend_from_slice(&len.to_le_bytes());
                for s in &samples {
                    w.extend_from_slice(&((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
                }
                std::fs::write(out, w).expect("write wav");
            }
            ExitCode::SUCCESS
        }
        "info" if args.len() >= 3 => {
            let data = std::fs::read(&args[1]).expect("read rom");
            let mut nes = runner::load_console(&data, std::path::Path::new(&args[1])).expect("load");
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
        "trace" if args.len() >= 3 => {
            // Debug aid: run a ROM and print the last instructions before a CPU jam
            // or the end of the run, with the opcode bytes and registers.
            let data = std::fs::read(&args[1]).expect("read rom");
            let mut nes = runner::load_console(&data, std::path::Path::new(&args[1])).expect("load");
            let frames: u64 = args[2].parse().unwrap_or(60);
            let keep: usize = flag_value(&args, "--last").and_then(|s| s.parse().ok()).unwrap_or(64);
            let script = flag_value(&args, "--input").map(|s| runner::parse_input(&s)).unwrap_or_default();
            runner::prepare_devices(&mut nes, &script);
            let mut ring = std::collections::VecDeque::with_capacity(keep);
            let start = nes.ppu.frame_count;
            let mut applied = u64::MAX;
            while nes.ppu.frame_count - start < frames && !nes.jammed {
                let f = nes.ppu.frame_count - start;
                if f != applied {
                    runner::apply_input(&mut nes, &script, f as u32);
                    applied = f;
                }
                let s = nes.cpu_state();
                let ops = [nes.peek(s.pc), nes.peek(s.pc.wrapping_add(1)), nes.peek(s.pc.wrapping_add(2))];
                if ring.len() == keep {
                    ring.pop_front();
                }
                ring.push_back((s, ops, nes.apu.irq(), nes.cart.irq(), nes.ppu.scanline, nes.ppu.dot));
                nes.step();
            }
            for (s, o, apu_irq, cart_irq, line, dot) in ring {
                println!(
                    "{:04X}  {:02X} {:02X} {:02X}  A:{:02X} X:{:02X} Y:{:02X} P:{:02X} SP:{:02X} CYC:{} PPU:{},{} IRQ:{}{}",
                    s.pc, o[0], o[1], o[2], s.a, s.x, s.y, s.p, s.sp, s.cycles, line, dot,
                    if apu_irq { "A" } else { "-" },
                    if cart_irq { "C" } else { "-" }
                );
            }
            println!("jammed={} frames={}", nes.jammed, nes.ppu.frame_count - start);
            ExitCode::SUCCESS
        }
        "scan" if args.len() >= 2 => {
            let (json, input, shots) = (flag_value(&args, "--json"), flag_value(&args, "--input"), flag_value(&args, "--shots"));
            runner::scan_dir(
                std::path::Path::new(&args[1]),
                &runner::ScanOptions {
                    frames: flag_value(&args, "--frames").and_then(|s| s.parse().ok()).unwrap_or(600),
                    json: json.as_deref(),
                    input: input.as_deref(),
                    shots: shots.as_deref(),
                },
            )
        }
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
