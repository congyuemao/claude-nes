use super::*;
fn tick(m: &mut dyn Mapper, n: usize) {
    for _ in 0..n {
        m.cpu_clock();
    }
}
fn edge(m: &mut dyn Mapper) {
    m.ppu_bus_address(0);
    tick(m, 3);
    m.ppu_bus_address(0x1000);
}

#[test]
fn namco108_derivatives_follow_unwrapped_chr_lines() {
    for id in [76, 88, 95, 154] {
        let mut m = board(id, 0, 8, 16);
        for (reg, v) in [(2, 7), (6, 11), (0, 0x20)] {
            m.cpu_write(0x8000, reg);
            m.cpu_write(0x8001, v);
        }
        assert_eq!(m.cpu_peek(0x8000), 11);
        match id {
            76 => assert_eq!(m.ppu_peek(0), 14),
            95 => {
                m.ppu_write(0x2000, 8);
                assert_eq!(m.ppu_peek(0x2400), 8);
                assert_eq!(m.ppu_peek(0x2800), 0);
            }
            _ => assert_eq!(m.ppu_peek(0x1000), 71),
        }
        if id == 154 {
            m.cpu_write(0xffff, 64);
            assert_eq!(m.base().mirroring, Mirroring::SingleScreenB);
        }
    }
}
#[test]
fn jaleco_nibbles_and_all_counter_widths() {
    let mut m = board(18, 0, 16, 8);
    m.cpu_write(0x8003, 1);
    m.cpu_write(0x8002, 5);
    m.cpu_write(0xb002, 8);
    m.cpu_write(0xb003, 2);
    assert_eq!((m.cpu_peek(0xa000), m.ppu_peek(0xc00)), (21, 40));
    for (control, n) in [(9, 16), (5, 256), (3, 4096), (1, 65536)] {
        for a in 0xe000..=0xe003 {
            m.cpu_write(a, 15);
        }
        m.cpu_write(0xf000, 0);
        m.cpu_write(0xf001, control);
        tick(&mut *m, n - 1);
        assert!(!m.irq());
        m.cpu_clock();
        assert!(m.irq());
    }
}
#[test]
fn irem_swap_hardwired_g101_and_h3001_irq() {
    for (id, sub) in [(32, 0), (32, 1), (65, 0)] {
        let mut m = board(id, sub, 8, 4);
        m.cpu_write(0x8000, 5);
        m.cpu_write(0xb004, 11);
        m.cpu_write(0x9000, if id == 65 { 128 } else { 3 });
        assert_eq!(m.cpu_peek(if sub == 1 { 0x8000 } else { 0xc000 }), 5);
        assert_eq!(m.ppu_peek(0x1000), 11);
        if sub == 1 {
            assert_eq!(m.base().mirroring, Mirroring::SingleScreenB);
        }
        if id == 65 {
            m.cpu_write(0x9006, 2);
            m.cpu_write(0x9004, 0);
            m.cpu_write(0x9003, 128);
            m.cpu_clock();
            assert!(!m.irq());
            m.cpu_clock();
            assert!(m.irq());
            m.cpu_write(0x9004, 0);
            assert!(!m.irq());
        }
    }
}
#[test]
fn sunsoft3_counter_port_and_sunsoft4_rom_nametables() {
    let mut m = board(67, 0, 8, 8);
    m.cpu_write(0xf800, 3);
    m.cpu_write(0x9800, 9);
    assert_eq!((m.cpu_peek(0x8000), m.ppu_peek(0x800)), (6, 18));
    m.cpu_write(0xc800, 0);
    m.cpu_write(0xc800, 1);
    m.cpu_write(0xd800, 16);
    m.cpu_clock();
    assert!(!m.irq());
    m.cpu_clock();
    assert!(m.irq());
    m.cpu_write(0xd800, 0);
    assert!(m.irq());
    m.cpu_write(0xd000, 0);
    assert!(!m.irq());
    let mut m = board(68, 0, 8, 32);
    m.cpu_write(0xc000, 5);
    m.cpu_write(0xd000, 6);
    m.cpu_write(0xe000, 17);
    assert_eq!(
        [0x2000, 0x2400, 0x2800, 0x2c00].map(|a| m.ppu_read(a)),
        [133, 133, 134, 134]
    );
    m.cpu_write(0xf000, 3);
    assert_eq!(m.cpu_peek(0x8000), 6);
}
#[test]
fn sunsoft4_ines_144k_image_is_the_nantettatte_dual_cartridge() {
    let mut bytes = image(68, 0, 9, 16);
    bytes[6] |= 2;
    bytes[7] &= 0xf0; // iNES 1.0
    bytes[8..16].fill(0);
    let mut m = create(&parse(&bytes).unwrap()).unwrap();
    // The fixed bank is the last internal bank, not the sub-cartridge.
    assert_eq!(m.cpu_peek(0xc000), 14);
    m.cpu_write(0xf000, 0); // external ROM, WRAM off: readable only while licensed
    assert_eq!(m.cpu_read(0x8000, 0xee), 0xee);
    m.cpu_write(0x6000, 0);
    assert_eq!(m.cpu_peek(0xa000), 17);
    tick(&mut *m, 107520);
    assert_eq!(m.cpu_read(0x8000, 0xee), 0xee);
    m.cpu_write(0xf000, 8 | 3);
    assert_eq!(m.cpu_peek(0x8000), 6);
    // A NES 2.0 header is taken at its word.
    let m = board(68, 0, 9, 16);
    assert_eq!(m.cpu_peek(0xc000), 16);
}
#[test]
fn vrc1_shared_chr_high_register_and_vrc3_irq() {
    let mut m = board(75, 0, 8, 16);
    m.cpu_write(0xc000, 8);
    m.cpu_write(0xe000, 3);
    m.cpu_write(0x9000, 2);
    assert_eq!((m.cpu_peek(0xc000), m.ppu_peek(0)), (8, 76));
    let mut m = board(73, 0, 8, 0);
    m.cpu_write(0xf000, 4);
    assert_eq!(m.cpu_peek(0x8000), 8);
    for (addr, v) in [
        (0x8000, 14),
        (0x9000, 15),
        (0xa000, 15),
        (0xb000, 15),
        (0xc000, 2),
    ] {
        m.cpu_write(addr, v);
    }
    m.cpu_clock();
    assert!(!m.irq());
    m.cpu_clock();
    assert!(m.irq());
    m.cpu_write(0xd000, 0);
    assert!(!m.irq());
    m.cpu_write(0xb000, 0);
    m.cpu_write(0xc000, 6);
    tick(&mut *m, 2);
    assert!(m.irq());
}
#[test]
fn taito_tc_banks_and_delayed_a12_irq() {
    for id in [33, 48] {
        let mut m = board(id, 0, 8, 8);
        m.cpu_write(0x8000, 0x07);
        m.cpu_write(0x8002, 5);
        assert_eq!((m.cpu_peek(0x8000), m.ppu_peek(0)), (7, 10));
        // TC0190: $8000 bit 6 is the mirroring (clear: vertical). The TC0690
        // moves it to $E000 and keeps the header's (horizontal) until then.
        let expect = if id == 33 { Mirroring::Vertical } else { Mirroring::Horizontal };
        assert_eq!(m.base().mirroring, expect);
        m.cpu_write(0xc000, 254);
        m.cpu_write(0xc001, 0);
        m.cpu_write(0xc002, 0);
        edge(&mut *m);
        edge(&mut *m);
        tick(&mut *m, 3);
        assert!(!m.irq());
        m.cpu_clock();
        // NES 2.0 mapper 33 is a TC0190 whatever it writes.
        assert_eq!(m.irq(), id == 48);
        m.cpu_write(0xc003, 0);
        assert!(!m.irq());
    }
}
#[test]
fn ines1_mapper_33_writing_tc0690_registers_is_a_tc0690() {
    let mut ines = info(33, 0, 8, 8);
    ines.nes2 = false;
    let mut m = create(&ines).unwrap();
    m.cpu_write(0xc000, 254);
    m.cpu_write(0xc001, 0);
    m.cpu_write(0xc002, 0);
    edge(&mut *m);
    edge(&mut *m);
    tick(&mut *m, 4);
    assert!(m.irq());
}
#[test]
fn taito_x1_ram_codes_chr_and_prg_decode() {
    for id in [80, 207, 82] {
        let mut m = board(id, 0, 8, 8);
        m.cpu_write(0x7efa, if id == 82 { 20 } else { 5 });
        assert_eq!(m.cpu_peek(0x8000), 5);
        m.cpu_write(0x7ef0, 0x8b);
        assert_eq!(m.ppu_peek(0), 10);
        if id == 82 {
            for (r, a, key) in [
                (0x7ef7, 0x6000, 0xca),
                (0x7ef8, 0x6800, 0x69),
                (0x7ef9, 0x7000, 0x84),
            ] {
                m.cpu_write(r, key);
                m.cpu_write(a, 44);
                assert_eq!(m.cpu_peek(a), 44);
                m.cpu_write(r, 0);
                assert_eq!(m.cpu_peek(a), 0);
            }
            m.cpu_write(0x7efd, 1);
            m.cpu_write(0x7eff, 0);
            m.cpu_write(0x7efe, 3);
            tick(&mut *m, 31);
            assert!(!m.irq());
            m.cpu_clock();
            assert!(m.irq());
            m.cpu_write(0x7eff, 0);
            assert!(!m.irq());
        } else {
            m.cpu_write(0x7e79, 0xa3);
            m.cpu_write(0x7f04, 51);
            assert_eq!(m.cpu_peek(0x7f84), 51);
        }
        if id == 207 {
            m.cpu_write(0x7ef1, 0);
            m.ppu_write(0x2400, 9);
            assert_eq!(m.ppu_peek(0x2000), 9);
            assert_eq!(m.ppu_peek(0x2800), 0);
        }
    }
}
#[test]
fn rambo_chr_extra_banks_and_both_irq_clocks() {
    let mut m = board(64, 0, 8, 8);
    m.cpu_write(0x8000, 0x28);
    m.cpu_write(0x8001, 19);
    assert_eq!(m.ppu_peek(0x400), 19);
    m.cpu_write(0x8000, 0x6f);
    m.cpu_write(0x8001, 9);
    assert_eq!(m.cpu_peek(0x8000), 9);
    for mode in [0, 1] {
        m.cpu_write(0xc000, 1);
        m.cpu_write(0xc001, mode);
        m.cpu_write(0xe001, 0);
        if mode == 1 {
            tick(&mut *m, 8);
        } else {
            for low in [15, 16, 16] {
                m.ppu_bus_address(0);
                tick(&mut *m, low);
                m.ppu_bus_address(0x1000);
                m.cpu_clock();
                assert!(!m.irq());
            }
        }
        assert!(!m.irq());
        m.cpu_clock();
        assert!(m.irq());
        m.cpu_write(0xe000, 0);
        assert!(!m.irq());
    }
}
#[test]
fn jaleco_speech_boards_decode_mask_rom_and_stop_at_end_marker() {
    for (id, port, start, idle, reset) in [
        (18, 0xf003, 2, 0, 1),
        (72, 0x9fff, 32, 48, 0),
        (86, 0x7000, 32, 48, 0),
        (92, 0x9fff, 32, 48, 0),
    ] {
        let mut i = info(id, 0, 16, 8);
        i.misc_rom = vec![0; 32768];
        i.misc_rom[..5].copy_from_slice(&[31, 0x5a, 0xa5, 0x69, 0x55]);
        let track = if id == 72 || id == 92 { 31 } else { 0 };
        i.misc_rom[5 + track * 2..7 + track * 2].copy_from_slice(&128u16.to_be_bytes());
        i.misc_rom[129..134].copy_from_slice(&[0x87, 2, 0x77, 0x70, 0]);
        let mut m = create(&i).unwrap();
        assert_eq!(m.audio_output(), 0.);
        m.cpu_write(port, start);
        m.cpu_clock();
        m.cpu_write(port, idle);
        assert!(
            (0..3000).any(|_| {
                m.cpu_clock();
                m.audio_output() > 0.
            }),
            "mapper {id}"
        );
        let saved = m.save_state();
        let playback = |m: &mut dyn Mapper| -> Vec<_> {
            (0..3000)
                .map(|_| {
                    m.cpu_clock();
                    m.audio_output().to_bits()
                })
                .collect()
        };
        let expected = playback(&mut *m);
        m.load_state(&saved).unwrap();
        assert_eq!(playback(&mut *m), expected);
        assert_eq!(m.audio_output(), 0.);
        m.cpu_write(port, start);
        assert!((0..3000).any(|_| {
            m.cpu_clock();
            m.audio_output() > 0.
        }));
        m.cpu_write(port, reset);
        assert_eq!(m.audio_output(), 0.);
    }
}

#[test]
fn onebus_banks_through_its_own_and_mmc3_registers_and_never_fires_on_a_zero_reload() {
    let rise = |m: &mut dyn Mapper| {
        m.ppu_bus_address(0);
        tick(m, 5);
        m.ppu_bus_address(0x1000);
    };
    let mut m = board(256, 0, 16, 32);
    assert_eq!(prg(&mut *m), [0, 0, 30, 31]);
    // MMC3 writes land in the SoC registers: R6/R7 are $4107/$4108.
    m.cpu_write(0x8000, 6);
    m.cpu_write(0x8001, 5);
    m.cpu_write(0x8000, 7);
    m.cpu_write(0x8001, 9);
    assert_eq!(prg(&mut *m), [5, 9, 30, 31]);
    m.cpu_write(0x4107, 3);
    assert_eq!(prg(&mut *m)[0], 3);
    // Bank mode 1 keeps five low bits; $410A supplies the outer 256 KiB half.
    m.cpu_write(0x410b, 1);
    m.cpu_write(0x410a, 0x20);
    assert_eq!(prg(&mut *m), [3 | 0x20, 9 | 0x20, 0x3e, 0x3f].map(|b| b & 31));
    // $410B bit 6 makes $4109 select the third bank. $8000 bit 6 swaps.
    m.cpu_write(0x410b, 0x40);
    m.cpu_write(0x410a, 0);
    m.cpu_write(0x4109, 12);
    m.cpu_write(0x8000, 0x40);
    assert_eq!(prg(&mut *m), [12, 9, 3, 31]);
    // CHR: $2016/$2017 are the 2 KiB banks, $2012-$2015 the 1 KiB banks.
    for (addr, value) in [(0x2016, 8), (0x2017, 20), (0x2012, 40), (0x2013, 41), (0x2014, 42), (0x2015, 43)] {
        assert!(m.owns_ppu_address(addr));
        m.snoop_cpu_write(addr, value);
    }
    assert!(!m.owns_ppu_address(0x2000) && !m.owns_ppu_address(0x2020));
    assert_eq!(chr(&mut *m), [8, 9, 20, 21, 40, 41, 42, 43]);
    // IRQ: a zero latch never fires; counting down from 2 does.
    m.cpu_write(0xc000, 0);
    m.cpu_write(0xc001, 0);
    m.cpu_write(0xe001, 0);
    for _ in 0..10 {
        rise(&mut *m);
    }
    assert!(!m.irq());
    m.cpu_write(0x4101, 2);
    m.cpu_write(0x4102, 0);
    rise(&mut *m); // reload 2
    rise(&mut *m); // 1
    assert!(!m.irq());
    rise(&mut *m); // 0
    assert!(m.irq());
    m.cpu_write(0x4103, 0);
    assert!(!m.irq());
}

#[test]
fn onebus_forcing_a_nonzero_counter_to_reload_zero_does_not_interrupt() {
    let mut m = board(256, 0, 2, 1);
    m.cpu_write(0xe001, 0);
    for latch in [1, 0] {
        m.cpu_write(0xc000, latch);
        m.cpu_write(0xc001, 0);
        m.ppu_bus_address(0);
        tick(&mut *m, 4);
        m.ppu_bus_address(0x1000);
    }
    assert!(!m.irq());
}

/// A quick save on a black screen: the TC0690 has shown itself, but neither
/// its counter nor A12 is in use.
#[test]
fn a_tc0690_at_rest_is_still_one_after_loading() {
    let mut ines = info(33, 0, 8, 8);
    ines.nes2 = false;
    let make = || create(&ines).unwrap();
    let mut m = make();
    tick(&mut *m, 300);
    let plain = m.save_state();
    m.cpu_write(0xe000, 0x40); // the TC0690's mirroring register
    let state = m.save_state();
    let mut moved = make();
    moved.load_state(&state).unwrap();
    assert_eq!(moved.name(), "Taito TC0690");
    moved.cpu_write(0x8000, 3); // no mirroring bit here on this chip
    assert_eq!(moved.base().mirroring, Mirroring::Horizontal);
    // And a TC0190 stays one, from the first cycle on.
    for state in [plain, make().save_state()] {
        let mut moved = make();
        moved.load_state(&state).unwrap();
        assert_eq!(moved.name(), "Taito TC0190");
    }
}

#[test]
fn restored_mapper_33_recognises_tc0690_from_either_board() {
    let mut i = info(33, 0, 2, 1);
    i.nes2 = false;
    let mut m = create(&i).unwrap();
    let before = m.save_state();
    m.cpu_write(0xc002, 0);
    let enabled = m.save_state();
    m.load_state(&before).unwrap();
    assert_eq!(m.name(), "Taito TC0690");

    let mut fresh = create(&i).unwrap();
    fresh.load_state(&enabled).unwrap();
    edge(&mut *fresh);
    tick(&mut *fresh, 4);
    assert!(fresh.irq());
}
