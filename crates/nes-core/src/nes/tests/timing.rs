//! Clocks, blanking, DMA and interrupts against the numbers and rules in the
//! NESdev wiki. The other tests here compare the console with itself, which says
//! nothing about a mistake that both sides share.

use super::*;

/// One CPU cycle that touches nothing, with the PPU at its end.
fn idle(nes: &mut Nes) {
    nes.read(0);
    nes.catch_up_ppu();
}

/// <https://www.nesdev.org/wiki/Cycle_reference_chart>: CPU cycles per frame, scanlines
/// between the picture and the NMI, and scanlines of blanking after it.
#[test]
fn frames_and_blanking_of_each_region() {
    // The cycles are for as many frames as it takes to make them whole.
    for (region, rendering, frames, cycles, before_nmi, after_nmi, cycles_after_nmi) in [
        (Region::Ntsc, true, 2, 59_561, 1, 20, 2273), // 29780.5 a frame, of 262 lines
        (Region::Ntsc, false, 3, 89_342, 1, 20, 2273), // 29780 2/3: no dot is skipped
        (Region::Pal, true, 2, 66_495, 1, 70, 7459), // 33247.5, of 312 lines
        (Region::Pal, false, 2, 66_495, 1, 70, 7459),
        (Region::Dendy, true, 1, 35_464, 51, 20, 2273), // 312 lines
        (Region::Dendy, false, 1, 35_464, 51, 20, 2273),
    ] {
        let mut nes = test_console();
        nes.set_region(region);
        nes.write(0x2001, if rendering { 0x18 } else { 0 });
        // The flag in $2002 rises with the NMI and falls at the end of the blanking.
        let until = |nes: &mut Nes, blanking: bool| {
            let from = nes.cycle_count;
            while (nes.peek(0x2002) & 0x80 != 0) != blanking {
                idle(nes);
                assert!(nes.cycle_count - from < 40_000);
            }
            nes.cycle_count
        };
        until(&mut nes, true);
        until(&mut nes, false);
        for _ in 0..2 {
            let start = until(&mut nes, true);
            assert_eq!(nes.ppu.scanline, 240 + before_nmi, "{region:?}");
            let blanking = until(&mut nes, false) - start;
            assert!((cycles_after_nmi..=cycles_after_nmi + 1).contains(&blanking), "{region:?}: {blanking} cycles");
            // The pre-render line follows, and is the last.
            assert_eq!(nes.ppu.scanline, 240 + before_nmi + after_nmi, "{region:?}");
            for _ in 1..frames {
                until(&mut nes, true);
                until(&mut nes, false);
            }
            let end = until(&mut nes, true);
            assert_eq!(end - start, cycles, "{region:?}, rendering {rendering}, {frames} frames");
            until(&mut nes, false);
        }
    }
}

/// <https://www.nesdev.org/wiki/DMA>, "Register conflicts": while a DMC fetch halts the
/// 2A03, it repeats the read it was about to make in every cycle but the fetch itself,
/// and $2007 moves on each time. "The 2A07 fixes these extra read problems".
#[test]
fn dmc_fetches_repeat_reads_on_ntsc_only() {
    for region in [Region::Ntsc, Region::Pal] {
        let mut nes = test_console();
        nes.set_region(region);
        for (addr, value) in [(0x2006, 0), (0x2006, 0), (0x4010, 0x4f), (0x4013, 0xff), (0x4015, 0x10)] {
            nes.write(addr, value);
        }
        let position = |nes: &Nes| nes.ppu.debug_regs().2;
        for _ in 0..50 {
            while !nes.need_halt {
                idle(&mut nes);
            }
            let (before, start) = (position(&nes), nes.cycle_count);
            nes.read(0x2007);
            let halted = nes.cycle_count - start - 1;
            // Halt, dummy and fetch, with an alignment cycle before the fetch if need be.
            assert!(matches!(halted, 3 | 4), "{region:?}: {halted} cycles");
            (0..4).for_each(|_| idle(&mut nes)); // the address changes some dots later
            let extra_reads = u64::from(position(&nes) - before) - 1;
            assert_eq!(extra_reads, if region == Region::Ntsc { halted - 1 } else { 0 }, "{region:?}, {halted} cycles");
        }
    }
}

/// <https://www.nesdev.org/wiki/CPU_interrupts>: an instruction looks for interrupts at
/// the end of its second-to-last cycle. A taken branch looks before its second cycle
/// and, only if it crosses a page, once more before its fourth.
#[test]
fn interrupts_are_polled_before_the_last_cycle_and_early_in_branches() {
    const HANDLER: u16 = 0xd000;
    let mut rom = vec![0xea; 16 + 0x4000]; // NOP
    rom[..16].copy_from_slice(b"NES\x1a\x01\0\0\0\0\0\0\0\0\0\0\0");
    for (at, code) in [
        (0xc100u16, &[0xad, 0x00, 0x00][..]), // LDA $0000
        (0xc200, &[0xd0, 0x20]),              // BNE $C222
        (0xc2f0, &[0xd0, 0x20]),              // BNE $C312
        (0xfffa, &[0x00, 0xd0]),
        (0xfffe, &[0x00, 0xd0]),
    ] {
        let at = 16 + usize::from(at - 0xc000);
        rom[at..at + code.len()].copy_from_slice(code);
    }
    const ZERO: u8 = crate::cpu::FLAG_Z;
    // The instruction, its flags, its cycles, where it leads, and the last cycle in
    // which an interrupt still comes right after it.
    let instructions = [
        ("NOP", 0xc000, 0, 2, 0xc001, 1),
        ("LDA absolute", 0xc100, 0, 4, 0xc103, 3),
        ("a branch not taken", 0xc200, ZERO, 2, 0xc202, 1),
        ("a branch in its page", 0xc200, 0, 3, 0xc222, 1),
        ("a branch to another page", 0xc2f0, 0, 4, 0xc312, 3),
    ];
    type Source = (&'static str, (u16, u8), fn(&Nes) -> bool);
    let sources: [Source; 2] =
        [("NMI", (0x2000, 0x80), |nes| nes.need_nmi), ("IRQ", (0x4017, 0), |nes| nes.run_irq)];
    for (line, (register, value), seen) in sources {
        let mut nes = Nes::from_rom(&rom).unwrap();
        nes.write(0x4017, 0x40);
        nes.p = 0;
        nes.write(register, value);
        let start = nes.save_state();
        let mut arrival = 0;
        while !seen(&nes) {
            idle(&mut nes);
            arrival += 1;
            assert!(arrival < 60_000, "no {line}");
        }
        for (name, at, flags, cycles, next, last) in instructions {
            for cycle in 1..=cycles {
                nes.load_state(&start).unwrap();
                (0..arrival - cycle).for_each(|_| idle(&mut nes));
                assert!(!seen(&nes));
                (nes.pc, nes.p) = (at, flags);
                let from = nes.cycle_count;
                nes.step();
                let what = format!("{line} in cycle {cycle} of {name}");
                if cycle <= last {
                    assert_eq!((nes.pc, nes.cycle_count - from), (HANDLER, cycles + 7), "{what}");
                } else {
                    assert_eq!((nes.pc, nes.cycle_count - from), (next, cycles), "{what}");
                    nes.step(); // one more NOP
                    assert_eq!((nes.pc, nes.cycle_count - from), (HANDLER, cycles + 2 + 7), "{what}");
                }
            }
        }
    }
}
