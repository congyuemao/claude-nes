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
        m.cpu_write(0x8000, 7);
        m.cpu_write(0x8002, 5);
        assert_eq!((m.cpu_peek(0x8000), m.ppu_peek(0)), (7, 10));
        m.cpu_write(0xc000, 254);
        m.cpu_write(0xc001, 0);
        m.cpu_write(0xc002, 0);
        edge(&mut *m);
        edge(&mut *m);
        tick(&mut *m, 3);
        assert!(!m.irq());
        m.cpu_clock();
        assert_eq!(m.irq(), id == 48);
        m.cpu_write(0xc003, 0);
        assert!(!m.irq());
    }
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
