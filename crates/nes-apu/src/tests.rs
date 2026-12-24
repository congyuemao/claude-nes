use super::*;
mod audio;
mod dma;
mod rates;

fn advance(apu: &mut Apu, cycles: usize) {
    for _ in 0..cycles {
        apu.clock();
    }
}

fn write_cycle(apu: &mut Apu, addr: u16, value: u8) {
    apu.clock();
    apu.write(addr, value);
}

fn half_frame(apu: &mut Apu) {
    write_cycle(apu, 0x4017, 0xc0);
    advance(apu, 5);
}

#[test]
fn two_full_sequences_in_each_region_and_mode() {
    for (region, first, second, third, fourth, fifth) in [
        (Region::Ntsc, 7457, 14913, 22371, 29829, 37281),
        (Region::Pal, 8313, 16627, 24939, 33253, 41565),
        (Region::Dendy, 7457, 14913, 22371, 29829, 37281),
    ] {
        for five in [false, true] {
            let mut frame = FrameCounter::new();
            frame.tick(region, true);
            frame.tick(region, false);
            frame.write(if five { 0x80 } else { 0 }, false);
            for delta in 1..=3 {
                let clocks = frame.tick(region, delta % 2 != 0);
                assert_eq!(
                    (clocks.quarter, clocks.half),
                    (five && delta == 3, five && delta == 3)
                );
            }
            let end = if five { fifth } else { fourth };
            for elapsed in 1..=2 * (end + 1) {
                let clocks = frame.tick(region, elapsed % 2 == 0);
                let pos = elapsed % (end + 1);
                let half = pos == second || pos == end;
                let quarter = pos == first || pos == third || half;
                assert_eq!(
                    (clocks.quarter, clocks.half),
                    (quarter, half),
                    "{region:?} {five} {elapsed}"
                );
                if five {
                    assert!(!frame.irq);
                }
            }
        }
    }
}

#[test]
fn frame_write_jitter_and_first_half_clock_through_registers() {
    for (write_cycle_index, delay) in [(8, 4), (9, 3)] {
        let mut apu = Apu::new(Region::Ntsc);
        write_cycle(&mut apu, 0x4015, 1);
        write_cycle(&mut apu, 0x4003, 0); // Length 10.
        advance(&mut apu, write_cycle_index - 1);
        apu.write(0x4017, 0xc0);
        advance(&mut apu, delay - 2);
        // The reload of 2 commits one clock before the forced half-frame.
        apu.write(0x4003, 0x18);
        apu.clock();
        // The forced half-frame decrements 2 to 1 and discards the pending 10.
        apu.write(0x4003, 0);
        apu.clock();
        advance(&mut apu, 14912);
        assert_eq!(apu.peek_status(), 1);
        apu.clock();
        assert_eq!(apu.peek_status(), 0);
    }
}

#[test]
fn frame_irq_window_and_acknowledgement_on_each_bus_cycle() {
    for (region, first) in [
        (Region::Ntsc, 29828),
        (Region::Pal, 33252),
        (Region::Dendy, 29828),
    ] {
        for (index, delay) in [(0, 4), (1, 3)] {
            for offset in 0..=3 {
                let mut apu = Apu::new(region);
                advance(&mut apu, index + 1);
                apu.write(0x4017, 0);
                advance(&mut apu, delay + first - 1);
                assert_eq!(apu.read_status(), 0);
                advance(&mut apu, 1 + offset);
                assert!(apu.irq());
                assert_eq!(apu.read_status(), 0x40);
                if offset < 3 {
                    assert!(apu.irq(), "simultaneous set and read");
                }
                advance(&mut apu, 4); // Next LDA absolute, as in 6-irq_flag_timing.
                assert_eq!(apu.read_status() != 0, offset < 2);
                assert!(!apu.irq());
            }
        }
    }
}

#[test]
fn irq_inhibit_acts_on_write_and_mode_change_alone_keeps_the_flag() {
    let mut apu = Apu::new(Region::Ntsc);
    advance(&mut apu, 29829);
    assert!(apu.irq());
    apu.write(0x4017, 0x80);
    advance(&mut apu, 7);
    assert!(apu.irq());
    apu.write(0x4017, 0x40);
    assert!(!apu.irq());
    advance(&mut apu, 90000);
    assert_eq!(apu.peek_status(), 0);
}

#[test]
fn pending_4017_write_allows_old_sequence_to_finish_its_half_clock() {
    let mut apu = Apu::new(Region::Ntsc);
    apu.write(0x4015, 1);
    apu.write(0x4003, 0x18); // Two half clocks until expiration.
    advance(&mut apu, 14912);
    apu.write(0x4017, 0xc0); // Cycle 14911, reset at 14914 (get).
    advance(&mut apu, 3);
    // Natural half clock at 14913 and an overlapping strobe at 14914.
    assert_eq!(apu.peek_status(), 1);
    advance(&mut apu, 14912);
    assert_eq!(apu.peek_status(), 1);
    apu.clock();
    assert_eq!(apu.peek_status(), 0);
}

#[test]
fn region_change_in_fifth_step_keeps_frame_sequencer_running() {
    let mut apu = Apu::new(Region::Pal);
    apu.write(0x4017, 0xc0);
    advance(&mut apu, 40000);
    apu.set_region(Region::Ntsc);
    apu.write(0x4015, 1);
    apu.write(0x4003, 0x18);
    advance(&mut apu, 37282);
    assert_eq!(apu.peek_status(), 0);
    assert!(!apu.irq());
}

#[test]
fn length_table_on_all_channels_and_4015_enables() {
    let counts = [
        10, 254, 20, 2, 40, 4, 80, 6, 160, 8, 60, 10, 14, 12, 26, 14, 12, 16, 24, 18, 48, 20, 96,
        22, 192, 24, 72, 26, 16, 28, 32, 30,
    ];
    for (index, count) in counts.into_iter().enumerate() {
        let mut apu = Apu::new(Region::Ntsc);
        for addr in [0x4003, 0x4007, 0x400b, 0x400f] {
            write_cycle(&mut apu, addr, (index << 3) as u8);
        }
        write_cycle(&mut apu, 0x4015, 15);
        assert_eq!(apu.peek_status(), 0);
        for addr in [0x4003, 0x4007, 0x400b, 0x400f] {
            write_cycle(&mut apu, addr, (index << 3) as u8);
        }
        for _ in 1..count {
            half_frame(&mut apu);
            assert_eq!(apu.read_status(), 15, "length index {index}");
        }
        half_frame(&mut apu);
        assert_eq!(apu.peek_status(), 0);
    }
}

#[test]
fn halt_writes_before_and_during_the_half_clock() {
    for (addr, halt_bit, mask) in [
        (0x4000, 0x20, 1),
        (0x4004, 0x20, 2),
        (0x4008, 0x80, 4),
        (0x400c, 0x20, 8),
    ] {
        for initially_halted in [false, true] {
            for clocks_until_half in [1, 2] {
                let mut apu = Apu::new(Region::Ntsc);
                write_cycle(&mut apu, 0x4015, mask);
                write_cycle(&mut apu, addr + 3, 0x18);
                half_frame(&mut apu); // One count left.
                write_cycle(&mut apu, addr, if initially_halted { halt_bit } else { 0 });
                write_cycle(&mut apu, 0x4017, 0x40);
                // The $4017 write takes effect after 3 clocks on this parity.
                advance(&mut apu, 3 + 14913 - clocks_until_half);
                apu.write(addr, if initially_halted { 0 } else { halt_bit });
                advance(&mut apu, clocks_until_half);
                let edge_halted = if clocks_until_half == 1 {
                    initially_halted
                } else {
                    !initially_halted
                };
                assert_eq!(apu.peek_status() == mask, edge_halted);
            }
        }
    }
}

#[test]
fn simultaneous_length_reload_samples_count_before_decrement() {
    for (addr, mask) in [(0x4003, 1), (0x4007, 2), (0x400b, 4), (0x400f, 8)] {
        for active in [false, true] {
            for offset in [-1isize, 0, 1] {
                let mut apu = Apu::new(Region::Ntsc);
                write_cycle(&mut apu, 0x4015, mask);
                if active {
                    apu.write(addr, 0x18);
                }
                half_frame(&mut apu);
                write_cycle(&mut apu, 0x4017, 0x40);
                // Three clocks to reset. At offset zero the next clock is the half-frame.
                advance(&mut apu, (3 + 14912 + offset) as usize);
                apu.write(addr, 0x18);
                advance(&mut apu, 2);
                let remaining = match (offset, active) {
                    (-1, _) => 1,
                    (0, true) => 0,
                    _ => 2,
                };
                for _ in 0..remaining {
                    assert_eq!(apu.peek_status(), mask);
                    half_frame(&mut apu);
                }
                assert_eq!(apu.peek_status(), 0, "address {addr:x} offset {offset}");
            }
        }
    }
}

#[test]
fn halt_set_on_half_frame_preserves_the_decremented_length() {
    let mut apu = Apu::new(Region::Ntsc);
    apu.write(0x4015, 1);
    write_cycle(&mut apu, 0x4003, 0x18); // Length 2.
    advance(&mut apu, 14912);
    apu.write(0x4000, 0x20);
    apu.clock(); // The first natural half-frame decrements 2 to 1 before halt commits.
    half_frame(&mut apu);
    assert_eq!(apu.peek_status(), 1);

    apu.write(0x4000, 0);
    half_frame(&mut apu);
    assert_eq!(apu.peek_status(), 0);
}

#[test]
fn half_frame_discards_reload_for_decremented_length_and_loads_zero_length() {
    for initially_active in [false, true] {
        let mut apu = Apu::new(Region::Ntsc);
        apu.write(0x4015, 1);
        apu.clock();
        if initially_active {
            apu.write(0x4003, 0x18); // Length 2.
        }
        advance(&mut apu, 14912);
        apu.write(0x4003, 0x28); // Request a reload of 4.
        assert_eq!(apu.peek_status(), u8::from(initially_active));
        apu.clock();
        assert_eq!(apu.peek_status(), 1);
        // The decremented length expires on the next half-frame, the reload on the fourth.
        for _ in 0..3 {
            half_frame(&mut apu);
            assert_eq!(apu.peek_status(), u8::from(!initially_active));
        }
        half_frame(&mut apu);
        assert_eq!(apu.peek_status(), 0);
    }
}

#[test]
fn pulse_duty_sequencer_and_disabled_sweep_mute() {
    for (duty, bits) in ["01000000", "01100000", "01111000", "10011111"]
        .iter()
        .enumerate()
    {
        let mut pulse = Pulse::new(true);
        pulse.length.enable(true);
        pulse.write(0, 0x1f | ((duty as u8) << 6));
        pulse.write(2, 8);
        pulse.write(3, 0);
        pulse.length.commit();
        for (phase, bit) in bits.bytes().enumerate() {
            if phase == 1 {
                pulse.tick();
            }
            if phase > 1 {
                for _ in 0..9 {
                    pulse.tick();
                }
            }
            assert_eq!(pulse.output(), if bit == b'1' { 15 } else { 0 });
        }
    }

    let mut pulse = Pulse::new(true);
    pulse.length.enable(true);
    pulse.write(0, 0xdf); // Inverted duty, phase zero is high.
    pulse.write(2, 7);
    pulse.write(3, 0);
    pulse.length.commit();
    assert_eq!(pulse.output(), 0);
    pulse.write(2, 8);
    assert_eq!(pulse.output(), 15);
    pulse.write(3, 4); // Disabled sweep, shift zero: target > $7ff.
    assert_eq!(pulse.output(), 0);
    pulse.write(1, 8); // Negated, zero shift does not mute pulse 1.
    assert_eq!(pulse.output(), 15);
}

#[test]
fn pulse_sweep_negate_and_divider_reload() {
    for (first, expected) in [(true, 49), (false, 50)] {
        let mut pulse = Pulse::new(first);
        pulse.length.enable(true);
        pulse.write(0, 0x1f);
        pulse.write(2, 100);
        pulse.write(3, 0);
        pulse.length.commit();
        pulse.write(1, 0xa9); // P=2, negative, shift 1.
        pulse.half_frame();
        pulse.half_frame();
        pulse.write(1, 0xa9);
        pulse.half_frame(); // Reload at nonzero divider preserves period.
        pulse.tick(); // Begin the high duty step.
        for _ in 0..expected {
            pulse.tick();
            assert_eq!(pulse.output(), 15);
        }
        pulse.tick();
        assert_eq!(pulse.output(), 0);
    }
}

#[test]
fn envelope_runs_under_constant_volume_and_loops() {
    let mut env = units::Envelope::default();
    env.configure(0x32); // Constant 2, loop, three quarter clocks per level.
    env.start = true;
    for _ in 0..4 {
        env.quarter_frame();
    }
    assert_eq!(env.volume(), 2);
    env.configure(0x22);
    assert_eq!(env.volume(), 14);
    for expected in (0..14).rev().chain(std::iter::once(15)) {
        for _ in 0..3 {
            env.quarter_frame();
        }
        assert_eq!(env.volume(), expected);
    }
}

#[test]
fn triangle_linear_reload_ultrasonic_timer_and_held_dac() {
    let mut tri = Triangle::default();
    tri.length.enable(true);
    tri.write(0, 0x81);
    tri.write(3, 0x18);
    tri.length.commit();
    tri.tick();
    assert_eq!(tri.output(), 15);
    tri.quarter_frame();
    tri.tick();
    assert_eq!(tri.output(), 14);
    tri.quarter_frame();
    tri.write(0, 1);
    tri.quarter_frame(); // One final reload, then clear reload flag.
    for _ in 0..3 {
        tri.tick();
    }
    assert_eq!(tri.output(), 11);
    tri.quarter_frame();
    tri.tick();
    assert_eq!(tri.output(), 11);
    tri.write(3, 0);
    tri.quarter_frame();
    tri.length.enable(false);
    tri.tick();
    assert_eq!(tri.output(), 11);
}

#[test]
fn noise_sequences_use_both_feedback_taps_and_regional_periods() {
    for (region, period) in [(Region::Ntsc, 16), (Region::Pal, 14), (Region::Dendy, 16)] {
        for mode in [0, 0x80] {
            let mut apu = Apu::new(region);
            apu.write(0x4015, 8);
            apu.write(0x400c, 0x1f);
            apu.write(0x400e, mode | 2);
            apu.write(0x400f, 0);
            let mut muted_steps = Vec::new();
            advance(&mut apu, 2); // First noise timer edge at CPU cycle 1.
            for step in 1..=32 {
                if apu.noise.output() == 0 {
                    muted_steps.push(step);
                }
                if step == 14 {
                    advance(&mut apu, period - 1);
                    assert_eq!(apu.noise.output(), 15);
                    apu.clock();
                } else {
                    advance(&mut apu, period);
                }
            }
            let expected = if mode == 0 {
                vec![15, 29, 30]
            } else {
                vec![15, 24, 30]
            };
            assert_eq!(muted_steps, expected);
        }
    }
}

/// <https://www.nesdev.org/wiki/APU_Noise>, the table of timer periods. Dendy
/// consoles have the APU timing of NTSC.
#[test]
fn all_sixteen_noise_periods_of_each_region() {
    let ntsc = [4, 8, 16, 32, 64, 96, 128, 160, 202, 254, 380, 508, 762, 1016, 2034, 4068];
    let pal = [4, 8, 14, 30, 60, 88, 118, 148, 188, 236, 354, 472, 708, 944, 1890, 3778];
    for (region, periods) in [(Region::Ntsc, ntsc), (Region::Pal, pal), (Region::Dendy, ntsc)] {
        for (rate, period) in periods.into_iter().enumerate() {
            let mut apu = Apu::new(region);
            for (addr, value) in [(0x4015, 8), (0x400c, 0x3f), (0x400e, rate as u8), (0x400f, 0)] {
                apu.write(addr, value);
            }
            // The register holds a single 1 at power-on. The first step takes it out
            // of bit 0, and 14 steps later the feedback is back there for one step.
            let mut cycles_at = |level| {
                let mut cycles = 0;
                while apu.noise.output() == level {
                    apu.clock();
                    cycles += 1;
                }
                cycles
            };
            cycles_at(0);
            assert_eq!([cycles_at(15), cycles_at(0)], [14 * period, period], "{region:?} rate {rate}");
        }
    }
}

/// Clocks of the timer per step of the sequencer, which is the period plus 1.
fn pulse_period(pulse: &mut Pulse) -> u16 {
    let mut ticks_at = |high: bool| {
        let mut ticks = 0;
        while (pulse.output() != 0) == high {
            pulse.tick();
            ticks += 1;
            assert!(ticks < 0x8000, "the channel is silent");
        }
        ticks
    };
    ticks_at(true);
    ticks_at(false);
    ticks_at(true) - 1
}

/// <https://www.nesdev.org/wiki/APU_Sweep>, "Updating the period": the period
/// changes if the divider stands at zero. After that the divider is reloaded if it
/// was zero or $4001 has been written, and else counts down.
#[test]
fn sweep_periods_and_a_reload_in_the_middle_of_one() {
    for p in 0..8u8 {
        for reload_after in 0..=p + 1 {
            let mut pulse = Pulse::new(false);
            pulse.length.enable(true);
            pulse.write(0, 0x3f); // 12.5%: one step of the sequencer is high
            pulse.write(2, 100);
            pulse.write(3, 0);
            pulse.length.commit();
            let sweep = 0x80 | p << 4 | 3; // up by an eighth
            pulse.write(1, sweep);
            let mut changes = Vec::new();
            let mut period = 100;
            for half_frame in 0..3 * (p + 1) + 1 {
                if half_frame == reload_after {
                    pulse.write(1, sweep);
                }
                pulse.half_frame();
                let now = pulse_period(&mut pulse);
                if now != period {
                    assert_eq!(now, period + period / 8);
                    changes.push(half_frame);
                }
                period = now;
            }
            // The write finds the divider at zero before the first and after the last count.
            let second = if (1..=p).contains(&reload_after) { reload_after + p + 1 } else { p + 1 };
            let expected: Vec<u8> = [0, second, second + p + 1, second + 2 * (p + 1)]
                .into_iter()
                .filter(|&half_frame| half_frame < 3 * (p + 1) + 1)
                .collect();
            assert_eq!(changes, expected, "P={p}, $4001 written before half-frame {reload_after}");
        }
    }
}
