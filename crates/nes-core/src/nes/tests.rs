//! Tests that look inside the console.

use super::*;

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
            nes.hooks.ppu_in_step = i < 2;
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
