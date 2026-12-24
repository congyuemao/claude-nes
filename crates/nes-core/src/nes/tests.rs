//! Tests that look inside the console.

use super::*;

mod boards;
mod damage;
mod files;
mod timing;

fn test_console() -> Nes {
    let mut rom = vec![0; 16 + 0x4000];
    rom[..5].copy_from_slice(b"NES\x1a\x01");
    Nes::from_rom(&rom).unwrap()
}

#[test]
fn ntsc_phase_follows_the_executed_pre_render_dots() {
    let mut nes = test_console();
    nes.run_frame();
    let mut first = nes.ppu.ntsc_line_phases()[0];
    // Power-on enters an odd field. Leave rendering off for two frames,
    // then enable it across two more pre-render lines.
    for (mask, dots) in [(0, 89342), (0, 89342), (0x18, 89341), (0x18, 89342)] {
        nes.write(0x2001, mask);
        let before = *nes.ppu.ntsc_line_phases();
        nes.run_frame();
        assert_eq!(nes.ppu.ntsc_previous_line_phases(), &before);
        first = (first + (dots % 3 * 8) as u8) % 12;
        for (y, &phase) in nes.ppu.ntsc_line_phases().iter().enumerate() {
            assert_eq!(phase, (first + (y % 3 * 4) as u8) % 12);
        }
    }
}

#[test]
fn zapper_never_samples_last_frames_pixel_in_the_output_pipeline() {
    let mut nes = test_console();
    nes.set_device(0, InputDevice::Zapper);
    nes.set_zapper(0, Some((0, 0)), false);
    nes.run_frame(); // start from vblank, after the power-on partial frame
    nes.ppu.palette[0] = 0x30;
    nes.run_frame();
    assert_eq!(nes.frame_buffer()[0], 0x30);
    nes.ppu.palette[0] = 0x0f;
    while (nes.ppu.scanline, nes.ppu.dot) != (0, 8) {
        nes.ppu.run_until(nes.ppu.master_clock + 4, &mut *nes.cart);
        assert_eq!(nes.bus_read(0x4016) & 8, 8);
    }
    assert_eq!(nes.frame_buffer()[0], 0x0f);
}

/// The game polls the light sensor and touches nothing else that would bring
/// the PPU to the present.
#[test]
fn the_zapper_sees_what_a_late_ppu_has_not_drawn_yet() {
    let mut rom = vec![0xea; 16 + 0x4000];
    rom[..16].copy_from_slice(b"NES\x1a\x01\0\0\0\0\0\0\0\0\0\0\0");
    // $C000: LDA $4017, AND #8, CLC, ADC $10, STA $10, LDA $11, ADC #0, STA $11, JMP $C000
    rom[16..34].copy_from_slice(&[
        0xad, 0x17, 0x40, 0x29, 0x08, 0x18, 0x65, 0x10, 0x85, 0x10, 0xa5, 0x11, 0x69, 0x00, 0x85, 0x11, 0x4c, 0x00,
    ]);
    rom[34] = 0xc0;
    rom[16 + 0x3ffc..16 + 0x3ffe].copy_from_slice(&[0x00, 0xc0]);
    let dark = [0, 1].map(|i| {
        let mut nes = Nes::from_rom(&rom).unwrap();
        nes.in_step = i == 0;
        nes.choose_ppu_sync();
        nes.set_device(1, InputDevice::Zapper);
        nes.ppu.palette[0] = 0x30;
        nes.run_frame();
        nes.ram[0x10..0x12].fill(0);
        [3, 77, 120, 200, 239].map(|y| {
            nes.set_zapper(1, Some((y, y)), false);
            nes.run_frame();
            // Bit 3 is set in the dark, so this counts in eights.
            u16::from_le_bytes([nes.ram[0x10], nes.ram[0x11]]) / 8
        })
    });
    assert_eq!(dark[0], dark[1]);
    // A poll takes 26 cycles, and there is light for some 20 of 262 lines.
    let polls = 5 * 29_781 / 26;
    assert!((polls * 85 / 100..polls * 96 / 100).contains(&dark[0][4].into()), "{} of {polls}", dark[0][4]);
}

#[test]
fn port_reads_restore_latched_vaus_and_live_zapper() {
    let mut nes = test_console();
    nes.set_device(0, InputDevice::Zapper);
    nes.set_zapper(0, None, true);
    nes.set_device(1, InputDevice::Vaus);
    nes.set_vaus(1, 0b0101_1001, false);
    nes.write(0x4016, 1);
    nes.read(0);
    nes.write(0x4016, 0);

    // Space port reads with another bus cycle so /OE clocks each bit.
    fn sample(nes: &mut Nes) -> u8 {
        nes.write(0, 0xe0);
        nes.read(0x4017)
    }
    assert_eq!(sample(&mut nes), 0xf0);
    nes.set_vaus(1, 0, true); // button is live, position waits for the next strobe
    assert_eq!(sample(&mut nes), 0xe8);
    let state = nes.save_state();
    nes.set_device(0, InputDevice::Joypad);
    nes.set_device(1, InputDevice::Joypad);
    nes.load_state(&state).unwrap();
    assert_eq!(nes.read(0x4016), 0xf8);
    for bit in [1, 0, 0, 1, 1, 0, 1] { // remaining six bits, then idle high
        assert_eq!(sample(&mut nes), 0xe8 | (bit << 4));
    }
}

/// The Famicom's paddle: button on $4016 bit 1, knob on $4017 bit 1, inverted and most
/// significant bit first, with both pads still on bit 0.
#[test]
fn the_famicom_paddle_uses_its_own_lines_beside_the_pads() {
    let mut nes = test_console();
    nes.set_device(1, InputDevice::Vaus);
    let sample = |nes: &mut Nes, position, fire| {
        nes.set_vaus(1, position, fire);
        nes.set_buttons(0, crate::BUTTON_A | crate::BUTTON_START); // 1st and 4th bit
        nes.set_buttons(1, crate::BUTTON_B); // 2nd bit
        nes.write(0x4016, 1);
        nes.read(0);
        nes.write(0x4016, 0);
        let mut bits = [0u16; 10]; // $4016 bits 0-4, then $4017 bits 0-4
        for _ in 0..8 {
            for port in 0..2 {
                nes.write(0, 0); // another bus cycle between the reads
                let value = nes.read(0x4016 + port);
                for bit in 0..5 {
                    let seen = &mut bits[usize::from(port * 5 + bit)];
                    *seen = *seen << 1 | u16::from(value >> bit & 1);
                }
            }
        }
        bits
    };
    // The NES version, as before: nothing on $4016, button bit 3, knob bit 4 of $4017,
    // where it takes the place of the pad.
    assert_eq!(sample(&mut nes, 0x5A, true), [0x90, 0, 0, 0, 0, 0, 0, 0, 0xFF, 0xA5]);
    nes.set_famicom_paddle(true);
    assert_eq!(sample(&mut nes, 0x5A, true), [0x90, 0xFF, 0, 0, 0, 0x40, 0xA5, 0, 0, 0]);
    assert_eq!(sample(&mut nes, 0xFF, false), [0x90, 0, 0, 0, 0, 0x40, 0, 0, 0, 0]);
    assert_eq!(sample(&mut nes, 0, false), [0x90, 0, 0, 0, 0, 0x40, 0xFF, 0, 0, 0]);

    // Which paddle it is comes with the cartridge. The state has the knob and what is
    // left of the shift register, and a second read in a row does not shift.
    let read = |nes: &mut Nes| {
        nes.write(0, 0);
        nes.read(0x4017) & 0x1F
    };
    nes.set_vaus(1, 0b1010_1111, false);
    nes.write(0x4016, 1);
    nes.read(0);
    nes.write(0x4016, 0);
    assert_eq!(read(&mut nes), 0);
    let state = nes.save_state();
    let mut other = test_console();
    other.set_famicom_paddle(true);
    other.load_state(&state).unwrap();
    for nes in [&mut nes, &mut other] {
        assert_eq!(read(nes), 0b11); // pad 2's B and the second knob bit
        assert_eq!(nes.read(0x4017) & 0x1F, 0b11);
        assert_eq!([read(nes), read(nes), read(nes)], [0, 0b10, 0]);
    }

    // Without the paddle, or with a Zapper, the lines are quiet again.
    for (device, quiet) in [(InputDevice::Joypad, 0), (InputDevice::Zapper, 8)] {
        nes.set_device(1, device);
        nes.write(0, 0);
        assert_eq!(nes.read(0x4016) & 0x1E, 0);
        assert_eq!(read(&mut nes) & 0x1E, quiet);
    }
}

#[test]
fn ram_is_zero_at_power_on_unless_a_game_needs_a_real_consoles() {
    let mut nes = test_console();
    assert!(nes.ram.iter().all(|&byte| byte == 0));
    nes.fill_ram_like_a_famicom();
    let line = [0, 255, 0, 255, 0, 255, 0, 255, 255, 0, 255, 0, 255, 0, 255, 0];
    assert!(nes.ram.chunks(16).all(|chunk| chunk == line));
}

/// Call every hook in every cycle, which is right for any board.
fn step_by_step(nes: &mut Nes) {
    nes.hooks = nes_cart::Hooks::ALL;
    nes.ppu.listen(true);
    nes.ppu_due = i64::MIN;
}

/// An MMC3 whose counter is driven late must interrupt in the same cycle,
/// whatever the game does with its registers and the PPU's.
#[test]
fn a_late_mmc3_interrupts_on_time() {
    let mut rom = vec![0xe8; 16 + 0x8000]; // INX all the way, with a jump back at the end
    rom[..16].copy_from_slice(b"NES\x1a\x02\x00\x40\x00\0\0\0\0\0\0\0\0");
    let prg = &mut rom[16..];
    prg[0x6000] = 0x58; // $E000: CLI
    prg[0x7e00..0x7e03].copy_from_slice(&[0x4c, 0x00, 0xe0]);
    // $FF00, the IRQ: acknowledge, enable again, count, and mix X, which tells
    // the time, into $12. A late interrupt changes nothing else.
    prg[0x7f00..0x7f11].copy_from_slice(&[
        0x8d, 0x00, 0xe0, 0x8d, 0x01, 0xe0, 0xe6, 0x10, 0x8a, 0x45, 0x12, 0x0a, 0x69, 0x00, 0x85, 0x12, 0x40,
    ]);
    prg[0x7f40..0x7f43].copy_from_slice(&[0x86, 0x11, 0x40]); // $FF40, the NMI: STX $11
    prg[0x7ffa..].copy_from_slice(&[0x40, 0xff, 0x00, 0xe0, 0x00, 0xff]);
    let mut consoles: [Nes; 3] = std::array::from_fn(|_| Nes::from_rom(&rom).unwrap());
    for (i, nes) in consoles.iter_mut().enumerate() {
        nes.ppu.plain = i == 0;
        if i < 2 {
            step_by_step(nes);
        } else {
            assert_eq!(nes.hooks.ppu, nes_cart::PpuSync::A12Counter);
        }
    }
    let mut random = 0x1b87_3593u32;
    let mut next = || {
        random ^= random << 13;
        random ^= random >> 17;
        random ^= random << 5;
        random >> 3
    };
    let mut interrupts = 0;
    for round in 0..8_000 {
        let (cycles, action, value) = (next() % 200, next() % 32, next() as u8);
        let (tables, lines) = (next() as u8, next() as u8);
        let count = consoles[0].ram[0x10];
        let states = consoles.each_mut().map(|nes| {
            if round % 20 == 0 {
                // What games do: a split some lines down the screen, and
                // nothing to make the PPU catch up on the way there.
                for (address, value) in [
                    (0x2000, tables & 0xb8), (0x2001, 0x1e), (0xe000, 0), (0xc000, lines >> (value & 7)),
                    (0xc001, 0), (0xe001, 0),
                ] {
                    nes.write(address, value);
                }
                nes.run_cycles(50_000);
            }
            nes.run_cycles(cycles.into());
            match action {
                0..=2 => nes.write(0xc000, if value < 200 { value & 15 } else { value }),
                3..=5 => nes.write(0xc001, 0),
                6 => nes.write(0xe000, 0),
                7..=9 => nes.write(0xe001, 0),
                // Rendering on, with every choice of pattern tables and NMI.
                10..=12 => nes.write(0x2001, 0x1e),
                13..=16 => nes.write(0x2000, value & 0xb8),
                17 => nes.write(0x2001, value & 0x18),
                18 | 19 => nes.write(0x2006, value & 0x1f),
                20 => nes.write(0x2007, value),
                21 => _ = nes.read(0x2007),
                22 | 23 => _ = nes.read(0x2002),
                24 => nes.write(0x4014, 0x02),
                _ => {}
            }
            // Mostly look without settling: a console that is asked all the
            // time never gets far behind.
            if round % 5 == 0 {
                nes.settle();
                nes.save_state()
            } else {
                Vec::new()
            }
        });
        let seen = consoles.each_ref().map(|nes| (nes.cpu_state(), [nes.ram[0x10], nes.ram[0x11], nes.ram[0x12]]));
        assert_eq!(seen[0], seen[1], "round {round}: late drawing shows");
        assert_eq!(seen[0], seen[2], "round {round}: the late counter shows");
        assert!(states[0] == states[1] && states[0] == states[2], "round {round}: state");
        interrupts += u32::from(consoles[0].ram[0x10] != count);
    }
    assert!(interrupts > 200, "an IRQ in only {interrupts} rounds");
}

/// The PPU's shortcuts (`ppu::spans`) and running it late (`timing`) must not
/// show, wherever in a line the CPU changes its registers.
#[test]
fn shortcuts_match_one_dot_at_a_time() {
    let rom = include_bytes!("../../../../games/star-basket/star-basket.nes");
    for region in [Region::Ntsc, Region::Pal, Region::Dendy] {
        // Dot by dot; every fetch on time but drawing late; whole tiles late.
        let mut consoles: [Nes; 3] = std::array::from_fn(|_| Nes::from_rom(rom).unwrap());
        for (i, nes) in consoles.iter_mut().enumerate() {
            nes.set_region(region);
            nes.ppu.plain = i == 0;
            if i < 2 {
                step_by_step(nes);
            }
        }
        let mut random = 0x2468_ace1u32;
        let mut next = || {
            random ^= random << 13;
            random ^= random >> 17;
            random ^= random << 5;
            random >> 3
        };
        for round in 0..1500 {
            let cycles = next() % if round % 10 == 0 { 20_000 } else { 90 };
            // Mostly the game runs; now and then something pokes a register.
            let (poke, value) = (next() % 24, next() as u8);
            let seen = consoles.each_mut().map(|nes| {
                nes.run_cycles(cycles.into());
                match poke {
                    0..=7 => nes.write(0x2000 | poke as u16, value),
                    8 => nes.write(0x2001, 0x1e),
                    9 => nes.write(0x2001, 0),
                    10 => nes.write(0x4014, 2),
                    11..=14 => return nes.read(0x2002),
                    15 => return nes.read(0x2004),
                    16 => return nes.read(0x2007),
                    _ => {}
                }
                0
            });
            assert_eq!(seen, [seen[0]; 3], "{region:?} round {round}: value read");
            let states = consoles.each_mut().map(|nes| {
                nes.settle();
                nes.save_state()
            });
            assert!(states[0] == states[1], "{region:?} round {round}: late drawing shows");
            assert!(states[0] == states[2], "{region:?} round {round}: a late PPU shows");
        }
    }
}

/// OAM and DMC DMA wait for the APU's get and put cycles, which the reset
/// button does not realign.
#[test]
fn reset_keeps_the_cpu_and_the_apu_on_the_same_cycle() {
    for cycles in [100_000, 100_001, 100_002, 100_003] {
        let mut nes = test_console();
        nes.run_cycles(cycles);
        let before = nes.cycle_count;
        nes.reset();
        assert_eq!(nes.cycle_count, before + 8);
    }
}

/// Only an arcade cabinet's picture carries the number of a palette.
#[test]
fn a_picture_with_foreign_colors_is_damaged() {
    let mut nes = test_console();
    nes.run_frame();
    let good = nes.save_state();
    for (pixel, fits) in [(0x1FF, true), (0x200, false), (0xFFFF, false)] {
        nes.ppu.frame_buffer_mut()[1000] = pixel;
        let state = nes.save_state();
        nes.load_state(&good).unwrap();
        assert_eq!(nes.load_state(&state).is_ok(), fits, "{pixel:04X}");
        if !fits {
            assert!(nes.save_state() == good);
        }
    }
}
