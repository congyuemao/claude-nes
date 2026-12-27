//! Debugging commands: the nestest CPU log comparison, register snapshots
//! (`info`) and the instructions leading up to a CPU jam (`trace`). The last two
//! also report every change of an FDS disk side.

use std::collections::VecDeque;

use nes_core::{CpuState, Nes};

use crate::script::Script;

/// Run nestest from $C000 ("automation mode") and compare registers and
/// cycle counts against the reference log line by line. The log has to cover
/// the whole run. nestest ends with an RTS that has no JSR; it takes two zeros
/// from the untouched stack, so after the last line the CPU is at $0001.
pub fn nestest(mut nes: Nes, log: &str) -> Result<(), String> {
    nes.pc = 0xC000;
    let mut compared = 0;
    for (line_no, line) in log.lines().enumerate().map(|(i, line)| (i + 1, line)) {
        if line.trim().is_empty() {
            continue;
        }
        let want = parse_nestest_line(line).ok_or_else(|| format!("log line {line_no} can't be read: {line}"))?;
        let got = nes.cpu_state();
        if got != want {
            return Err(format!(
                "MISMATCH at log line {line_no}:\n  expected {}\n  got      {}\n  line: {line}",
                nestest_regs(&want),
                nestest_regs(&got)
            ));
        }
        nes.step();
        compared += 1;
    }
    if compared == 0 {
        return Err("The log has no line to compare with.".into());
    }
    if nes.pc != NESTEST_END {
        return Err(format!(
            "The log stops after {compared} instructions at ${:04X}, before nestest has finished: it is incomplete.",
            nes.pc
        ));
    }
    // Error codes of the official and the unofficial opcodes.
    let codes = (nes.peek(2), nes.peek(3));
    if codes != (0, 0) {
        return Err(format!("nestest itself reports errors: $0002={:02X} $0003={:02X}", codes.0, codes.1));
    }
    println!(
        "nestest: registers and cycle count match in all {compared} lines (official+unofficial). $0002=00 $0003=00"
    );
    Ok(())
}

/// Where the RTS that ends nestest goes.
const NESTEST_END: u16 = 0x0001;

fn nestest_regs(s: &CpuState) -> String {
    format!("PC:{:04X} A:{:02X} X:{:02X} Y:{:02X} P:{:02X} SP:{:02X} CYC:{}", s.pc, s.a, s.x, s.y, s.p, s.sp, s.cycles)
}

fn parse_nestest_line(line: &str) -> Option<CpuState> {
    let pc = u16::from_str_radix(line.get(0..4)?, 16).ok()?;
    let field = |key: &str| -> Option<&str> {
        let rest = &line[line.find(key)? + key.len()..];
        Some(&rest[..rest.find(' ').unwrap_or(rest.len())])
    };
    let reg = |key: &str| u8::from_str_radix(field(key)?, 16).ok();
    Some(CpuState {
        pc,
        a: reg("A:")?,
        x: reg("X:")?,
        y: reg("Y:")?,
        p: reg("P:")?,
        sp: reg("SP:")?,
        cycles: field("CYC:")?.parse().ok()?,
    })
}

/// Reports the disk side in the drive (or on its way in) when it changes.
struct DiskWatch(Option<usize>);

impl DiskWatch {
    fn look(&mut self, nes: &Nes, frame: u64) {
        let side = nes.disk_inserted();
        if side != self.0 {
            println!("frame {frame:5} disk: {}", side.map_or("none".to_owned(), nes_core::disk_side_name));
            self.0 = side;
        }
    }
}

/// Print CPU and PPU registers ten times over `frames` frames.
pub fn info(mut nes: Nes, frames: u32) {
    if let Some(damage) = nes.damage() {
        println!("{damage}");
    }
    let mut disk = DiskWatch(None);
    disk.look(&nes, 0);
    for f in 0..frames {
        nes.run_frame();
        disk.look(&nes, f.into());
        if f % (frames / 10).max(1) == 0 || f + 1 == frames {
            let (c, m, v, t) = nes.ppu.debug_regs();
            let s = nes.cpu_state();
            println!(
                "frame {f:5} pc={:04X} a={:02X} x={:02X} y={:02X} p={:02X} sp={:02X} ctrl={c:02X} mask={m:02X} v={v:04X} t={t:04X} jam={}",
                s.pc, s.a, s.x, s.y, s.p, s.sp, nes.jammed
            );
        }
    }
}

/// Step up to `steps` instructions and print the last 60, stopping early at
/// `until_pc` (or, without it, at a BRK opcode).
pub fn info_trace(mut nes: Nes, steps: u32, until_pc: Option<u16>) {
    let mut last = VecDeque::with_capacity(60);
    for _ in 0..steps {
        let s = nes.cpu_state();
        if last.len() == 60 {
            last.pop_front();
        }
        last.push_back(format!(
            "{:04X} op={:02X} a={:02X} x={:02X} y={:02X} p={:02X} sp={:02X} cyc={} sl={} dot={}",
            s.pc,
            nes.peek(s.pc),
            s.a,
            s.x,
            s.y,
            s.p,
            s.sp,
            s.cycles,
            nes.ppu.scanline,
            nes.ppu.dot
        ));
        nes.step();
        if until_pc.map_or(nes.peek(nes.pc) == 0x00, |pc| nes.pc == pc) {
            println!(
                "stopped: pc={:04X} apu_irq={} cart_irq={} $4015={:02X}",
                nes.pc,
                nes.apu.irq(),
                nes.cart.irq(),
                nes.apu.peek_status()
            );
            break;
        }
    }
    for line in &last {
        println!("{line}");
    }
}

/// Several minutes of instructions, and less than a gigabyte.
pub const TRACE_LIMIT: usize = 10_000_000;

/// Run `frames` frames and print the last `keep` instructions before a CPU
/// jam or the end of the run, with opcode bytes, registers and IRQ lines.
pub fn trace(mut nes: Nes, frames: u64, keep: usize, script: &Script) {
    script.connect_devices(&mut nes);
    let mut ring = VecDeque::new();
    let start = nes.ppu.frame_count;
    let mut applied = u64::MAX;
    let mut disk = DiskWatch(nes.disk_inserted());
    while nes.ppu.frame_count - start < frames && !nes.jammed {
        let f = nes.ppu.frame_count - start;
        if f != applied {
            script.apply(&mut nes, f as u32);
            disk.look(&nes, f);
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
            s.pc,
            o[0],
            o[1],
            o[2],
            s.a,
            s.x,
            s.y,
            s.p,
            s.sp,
            s.cycles,
            line,
            dot,
            if apu_irq { "A" } else { "-" },
            if cart_irq { "C" } else { "-" }
        );
    }
    println!("jammed={} frames={}", nes.jammed, nes.ppu.frame_count - start);
}
