use super::*;

fn action_reg(m: &mut dyn Mapper, reg: u8, value: u8) {
    m.cpu_write(0x5fff, reg);
    m.cpu_write(0xa123, value);
}

#[test]
fn action53_all_modes_and_sizes_keep_the_fixed_half_from_the_outer_register() {
    let mut m = board(28, 0, 64, 0);
    assert_eq!(m.cpu_read(0xffff - 1, 0), 127);
    action_reg(&mut *m, 0x81, 0x12); // 16 KiB banks 36/37
    action_reg(&mut *m, 1, 0x0b);
    // Expected 16 KiB bank numbers read directly from the board's address-line table.
    for (size, pair32, switched) in [(0, 36, 37), (1, 38, 39), (2, 38, 35), (3, 38, 43)] {
        for mode in 0..4 {
            action_reg(&mut *m, 0x80, size * 16 + mode * 4);
            let (lo, hi) = match mode {
                2 => (36, switched),
                3 => (switched, 37),
                _ => (pair32, pair32 + 1),
            };
            assert_eq!(
                prg(&mut *m),
                [lo * 2, lo * 2 + 1, hi * 2, hi * 2 + 1],
                "outer size {size}, bank mode {mode}"
            );
        }
    }
}

#[test]
fn action53_chr_ram_and_one_screen_user_writes() {
    let mut bytes = image(28, 0, 4, 0);
    bytes[7] &= !8; // legacy iNES has no CHR RAM size field
    let (_, mut m) = crate::load(&bytes).unwrap();
    for bank in 0..4 {
        action_reg(&mut *m, 0, bank);
        m.ppu_write(0x1234, bank);
    }
    for bank in 0..4 {
        action_reg(&mut *m, 0, bank);
        assert_eq!(m.ppu_read(0x1234), bank);
    }
    action_reg(&mut *m, 1, 0x10);
    assert_eq!(m.base().mirroring, Mirroring::SingleScreenB);
    action_reg(&mut *m, 0, 1);
    assert_eq!(m.base().mirroring, Mirroring::SingleScreenA);
    for (mode, mirroring) in [(2, Mirroring::Vertical), (3, Mirroring::Horizontal)] {
        action_reg(&mut *m, 0x80, mode);
        action_reg(&mut *m, 0, 0x10);
        action_reg(&mut *m, 1, 0);
        assert_eq!(m.base().mirroring, mirroring);
    }
}

#[test]
fn unrom512_conflicts_flash_decode_and_chr_ram_size() {
    for (sub, battery, conflict) in [
        (0, false, true),
        (0, true, false),
        (1, false, false),
        (2, false, true),
    ] {
        let mut bytes = image(30, sub, 8, 0);
        bytes[11] = 9; // 32 KiB
        if battery {
            bytes[6] |= 2;
        }
        let (_, mut m) = crate::load(&bytes).unwrap();
        m.cpu_write(0xbfff, 3);
        assert_eq!(m.cpu_read(0x8000, 0), if conflict { 6 } else { 0 });
        m.cpu_write(0xc000, 3); // fixed bank drives 14
        assert_eq!(m.cpu_read(0x8000, 0), if conflict { 4 } else { 6 });
        assert_eq!(m.cpu_read(0xc000, 0), 14);
        for bank in 0..4 {
            m.cpu_write(0xffff, bank << 5);
            m.ppu_write(0x1234, bank + 1);
        }
        for bank in 0..4 {
            m.cpu_write(0xffff, bank << 5);
            assert_eq!(m.ppu_read(0x1234), bank + 1);
        }
        assert_eq!(m.cpu_read(0x6000, 0xad), 0xad);
    }
    let mut bytes = image(30, 0, 8, 0);
    bytes[7] &= !8;
    let (_, mut m) = crate::load(&bytes).unwrap();
    m.ppu_write(0x88, 1);
    m.cpu_write(0xffff, 0x60);
    m.ppu_write(0x88, 4);
    m.cpu_write(0xffff, 0);
    assert_eq!(m.ppu_read(0x88), 1);
}

#[test]
fn unrom512_load_preserves_all_four_header_wirings_and_submapper_three() {
    for (flags, expected) in [
        (0, Mirroring::Horizontal),
        (1, Mirroring::Vertical),
        (8, Mirroring::SingleScreenB),
        (9, Mirroring::FourScreen),
    ] {
        let mut bytes = image(30, 1, 4, 0);
        bytes[6] |= flags;
        bytes[11] = 9;
        let (_, mut m) = crate::load(&bytes).unwrap();
        m.cpu_write(0xffff, 0x80);
        assert_eq!(m.base().mirroring, expected);
        if flags == 8 {
            m.ppu_write(0x2000, 0xa0);
            m.cpu_write(0xffff, 0);
            assert_eq!(m.ppu_read(0x2c00), 0);
            m.cpu_write(0xffff, 0x80);
            assert_eq!(m.ppu_read(0x2c00), 0xa0);
        }
        if flags == 9 {
            for page in 0..4 {
                m.ppu_write(0x2000 + page * 0x400, 10 + page as u8);
                m.ppu_write(0x3000 + page * 0x400, 20 + page as u8);
            }
            m.cpu_write(0xffff, 0x60);
            for page in 0..4 {
                assert_eq!(m.ppu_read(page * 0x400), 10 + page as u8);
                assert_eq!(m.ppu_read(0x1000 + page * 0x400), 20 + page as u8);
            }
        }
    }
    let mut m = board(30, 3, 4, 0);
    m.cpu_write(0xffff, 0x80);
    assert_eq!(m.base().mirroring, Mirroring::Vertical);
    m.cpu_write(0xffff, 0);
    assert_eq!(m.base().mirroring, Mirroring::Horizontal);
}
