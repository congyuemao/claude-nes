use super::*;

fn serial(m: &mut dyn Mapper, addr: u16, data: u8) {
    for bit in 0..5 {
        m.cpu_clock();
        m.cpu_clock();
        m.cpu_write(addr, (data >> bit) & 1);
    }
}

#[test]
fn mmc1_fifth_write_selects_register_and_consecutive_writes_are_inhibited() {
    let mut m = board(1, 0, 16, 4);
    m.cpu_write(0xa000, 1);
    for _ in 0..2 {
        m.cpu_clock();
        m.cpu_write(0xe000, 0); // both writes are in the consecutive run
    }
    for bit in [1, 0, 0] {
        m.cpu_clock();
        m.cpu_clock();
        m.cpu_write(0xc000, bit);
    }
    assert_eq!(prg(&mut *m), [0, 1, 30, 31]);
    m.cpu_clock();
    m.cpu_clock();
    m.cpu_write(0xe000, 0);
    assert_eq!(prg(&mut *m), [6, 7, 30, 31]);

    serial(&mut *m, 0x8000, 2); // 32 KiB PRG mode
    assert_eq!(prg(&mut *m), [4, 5, 6, 7]);
    m.cpu_clock();
    m.cpu_write(0xe000, 0x80); // D7 is accepted even on the following cycle
    assert_eq!(prg(&mut *m), [6, 7, 30, 31]);
    assert_eq!(m.base().mirroring, Mirroring::Vertical);
}

#[test]
fn mmc1_chr_modes_serial_reset_and_serom() {
    let mut m = board(1, 0, 8, 8);
    serial(&mut *m, 0xa000, 5);
    assert_eq!(chr(&mut *m), [16, 17, 18, 19, 20, 21, 22, 23]);
    serial(&mut *m, 0xc000, 9);
    serial(&mut *m, 0x8000, 0x1b);
    serial(&mut *m, 0xe000, 3);
    assert_eq!(prg(&mut *m), [0, 1, 6, 7]);
    assert_eq!(chr(&mut *m), [20, 21, 22, 23, 36, 37, 38, 39]);
    assert_eq!(m.base().mirroring, Mirroring::Horizontal);
    m.cpu_clock();
    m.cpu_clock();
    m.cpu_write(0xe000, 1); // partial serial load
    m.cpu_clock();
    m.cpu_write(0xe000, 0x80);
    serial(&mut *m, 0xe000, 2);
    assert_eq!(prg(&mut *m), [4, 5, 14, 15]);
    let mut serom = board(1, 5, 2, 4);
    serial(&mut *serom, 0xe000, 1);
    assert_eq!(prg(&mut *serom), [0, 1, 2, 3]);
}

#[test]
fn sxrom_outer_prg_and_ram_banks_follow_live_chr_address_pins() {
    let mut bytes = image(1, 0, 32, 0);
    bytes[10] = 9; // 32 KiB WRAM
    let mut m = create(&parse(&bytes).unwrap()).unwrap();
    serial(&mut *m, 0x8000, 0x1c);
    serial(&mut *m, 0xa000, 0x14); // outer PRG 1, WRAM 1
    serial(&mut *m, 0xc000, 0x08); // outer PRG 0, WRAM 2
    serial(&mut *m, 0xe000, 3);
    m.cpu_write(0x6012, 0x11);
    assert_eq!(prg(&mut *m), [38, 39, 62, 63]);
    m.ppu_bus_address(0x1000);
    assert_eq!(prg(&mut *m), [6, 7, 30, 31]);
    assert_eq!(m.cpu_read(0x6012, 0), 0);
    m.cpu_write(0x6012, 0x22);
    m.ppu_bus_address(0);
    assert_eq!(m.cpu_read(0x6012, 0), 0x11);
    serial(&mut *m, 0xe000, 0x13);
    m.cpu_write(0x6012, 0x55);
    assert_eq!(m.cpu_read(0x6012, 0x77), 0x77);
    serial(&mut *m, 0xe000, 3);
    assert_eq!(m.cpu_read(0x6012, 0), 0x11);
    // In 8 KiB CHR mode bank 0 drives the pins for both pattern tables.
    serial(&mut *m, 0x8000, 0x0c);
    m.ppu_bus_address(0x1000);
    assert_eq!(m.cpu_read(0x6012, 0), 0x11);
}

#[test]
fn sorom_uses_bit_three_of_the_chr_bank_for_wram() {
    let mut bytes = image(1, 0, 8, 0);
    bytes[10] = 8; // 16 KiB WRAM
    let mut m = create(&parse(&bytes).unwrap()).unwrap();
    m.cpu_write(0x6123, 0x12);
    serial(&mut *m, 0xa000, 8);
    m.cpu_write(0x6123, 0x34);
    serial(&mut *m, 0xa000, 4);
    assert_eq!(m.cpu_read(0x6123, 0), 0x12);
}

#[test]
fn mmc2_and_mmc4_switch_chr_after_the_triggering_read_only() {
    for mapper in [9, 10] {
        let mut m = board(mapper, 0, 8, 4);
        m.cpu_write(0xa123, 3);
        let banks = if mapper == 9 {
            [3, 13, 14, 15]
        } else {
            [6, 7, 14, 15]
        };
        assert_eq!(prg(&mut *m), banks);
        m.cpu_write(0x6000, 0x55);
        assert_eq!(
            m.cpu_read(0x6000, 0xcd),
            if mapper == 9 { 0xcd } else { 0x55 }
        );

        for (addr, bank) in [(0xb000, 1), (0xc000, 2), (0xd000, 3), (0xe000, 4)] {
            m.cpu_write(addr, bank);
        }
        m.ppu_read(0x0fe8);
        m.ppu_bus_address(0xfd8);
        m.ppu_peek(0xfd8);
        m.ppu_write(0xfd8, 0);
        assert_eq!(m.ppu_read(0), 8);
        assert_eq!(m.ppu_read(0x0fdf), 11);
        assert_eq!(m.ppu_read(0), if mapper == 9 { 8 } else { 4 });
        m.ppu_read(0x0fe8);
        assert_eq!(m.ppu_read(0x0fd8), 11);
        assert_eq!(m.ppu_read(0), 4);
        m.ppu_read(0x0fe9);
        assert_eq!(m.ppu_read(0), if mapper == 9 { 4 } else { 8 });

        for row in 0..8 {
            m.ppu_read(0x1fe8 + row);
            assert_eq!(m.ppu_read(0x1fd8 + row), 19);
            assert_eq!(m.ppu_read(0x1000), 12);
            m.ppu_read(0x1ff0);
            assert_eq!(m.ppu_read(0x1000), 12);
        }
        m.cpu_write(0xffff, 1);
        assert_eq!(m.base().mirroring, Mirroring::Horizontal);
    }
}

fn bank(m: &mut dyn Mapper, index: u8, value: u8) {
    m.cpu_write(0x9ffe, index);
    m.cpu_write(0x9fff, value);
}

fn rise(m: &mut dyn Mapper, clocks: usize) {
    m.ppu_bus_address(0x2000);
    for _ in 0..clocks {
        m.cpu_clock();
        m.ppu_bus_address(0x0004); // further low fetches must not restart the filter
    }
    m.ppu_bus_address(0x1000);
}

#[test]
fn mmc3_prg_chr_inversion_and_write_protection() {
    let mut bytes = image(4, 0, 16, 16);
    bytes[10] = 7;
    let mut m = create(&parse(&bytes).unwrap()).unwrap();
    for (i, data) in [9, 17, 24, 25, 26, 27, 0xc5, 0xc6].into_iter().enumerate() {
        bank(&mut *m, i as u8, data);
    }
    assert_eq!(prg(&mut *m), [5, 6, 30, 31]);
    assert_eq!(chr(&mut *m), [8, 9, 16, 17, 24, 25, 26, 27]);
    m.cpu_write(0x8000, 0xc0);
    assert_eq!(prg(&mut *m), [30, 6, 5, 31]);
    assert_eq!(chr(&mut *m), [24, 25, 26, 27, 8, 9, 16, 17]);
    for (value, expected) in [(0, Mirroring::Vertical), (1, Mirroring::Horizontal)] {
        m.cpu_write(0xbffe, value);
        assert_eq!(m.base().mirroring, expected);
    }
    m.cpu_write(0xbfff, 0x80);
    m.cpu_write(0x7123, 0x42);
    m.cpu_write(0xa001, 0xc0);
    m.cpu_write(0x7123, 0xee);
    assert_eq!(m.cpu_read(0x7123, 0xad), 0x42);
    m.cpu_write(0xa001, 0);
    assert_eq!(m.cpu_read(0x7123, 0xad), 0xad);
    bytes[6] |= 8;
    let mut four = create(&parse(&bytes).unwrap()).unwrap();
    four.cpu_write(0xa000, 1);
    for i in 0..4 {
        four.ppu_write(0x2000 + i * 0x400, i as u8);
    }
    for i in 0..4 {
        assert_eq!(four.ppu_read(0x2000 + i * 0x400), i as u8);
    }
}

#[test]
fn mmc3_counts_only_rises_after_four_uninterrupted_low_m2_clocks() {
    let mut m = board(4, 0, 2, 1);
    m.cpu_write(0xc000, 1);
    m.cpu_write(0xe001, 0);
    rise(&mut *m, 4); // reload 1
    for n in [0, 1, 2, 3] {
        rise(&mut *m, n);
        assert!(!m.irq());
    }
    for _ in 0..8 {
        m.cpu_clock();
        m.ppu_bus_address(0x1400);
    }
    assert!(!m.irq());
    rise(&mut *m, 4);
    assert!(m.irq());
    rise(&mut *m, 4);
    assert!(m.irq()); // remains asserted even after counter reloads
    m.cpu_write(0xe000, 0);
    rise(&mut *m, 4); // decrements to 0 while disabled
    assert!(!m.irq());
    m.cpu_write(0xe001, 0);
    rise(&mut *m, 4); // reload
    assert!(!m.irq());
    rise(&mut *m, 4);
    assert!(m.irq());
}

#[test]
fn mmc3_old_and_new_zero_reload_and_decrement_behaviors() {
    for sub in [0, 1, 4] {
        let mut m = board(4, sub, 2, 1);
        m.cpu_write(0xc000, 0);
        m.cpu_write(0xe001, 0);
        for _ in 0..2 {
            rise(&mut *m, 4); // automatic 0 -> 0
            // MMC3B/C (sub 0) fire on an automatic 0 -> 0 reload; MMC3A (4) and MMC6 (1) do not.
            assert_eq!(m.irq(), sub == 0);
            m.cpu_write(0xe000, 0);
            m.cpu_write(0xe001, 0);
        }
        m.cpu_write(0xc001, 0); // manual reload raises counter bits before the edge
        assert!(!m.irq());
        rise(&mut *m, 4);
        assert!(m.irq());
        m.cpu_write(0xe000, 0);
        m.cpu_write(0xc000, 2);
        rise(&mut *m, 4);
        m.cpu_write(0xe001, 0);
        rise(&mut *m, 4);
        assert!(!m.irq());
        rise(&mut *m, 4);
        assert!(m.irq());
    }
}

#[test]
fn mmc6_permissions_gate_both_halves_and_all_mirrors() {
    let mut m = board(4, 1, 8, 1);
    bank(&mut *m, 0x26, 3);
    assert_eq!(m.cpu_read(0x8000, 0), 3);
    m.cpu_write(0xa001, 0x30);
    m.cpu_write(0x7c12, 0x12);
    m.cpu_write(0x7212, 0x34);
    assert_eq!(m.cpu_peek(0x7012), 0x12);
    assert_eq!(m.cpu_read(0x7212, 0xcd), 0);
    assert_eq!(m.cpu_read(0x6012, 0xcd), 0xcd);
    m.cpu_write(0xa001, 0xf0);
    assert_eq!(m.cpu_read(0x7212, 0xcd), 0);
    m.cpu_write(0x7e12, 0x34);
    m.cpu_write(0xa001, 0xa0);
    m.cpu_write(0x7612, 0x56);
    assert_eq!(m.cpu_read(0x7212, 0xcd), 0x34);
    m.cpu_write(0x8000, 0); // continuously clears $A001
    m.cpu_write(0xa001, 0xf0);
    m.cpu_write(0x8000, 0x20);
    assert_eq!(m.cpu_read(0x7012, 0xcd), 0xcd);
    m.cpu_write(0xa001, 0x80);
    assert_eq!(m.cpu_read(0x7012, 0xcd), 0);
    assert_eq!(m.cpu_read(0x7212, 0xcd), 0x34);
}

#[test]
fn mmc3_adjacent_manual_reloads_and_power_cycle() {
    let mut m = board(4, 0, 8, 2);
    m.cpu_write(0xe001, 0);
    m.cpu_write(0xc001, 0);
    rise(&mut *m, 4);
    assert!(m.irq());
    m.cpu_write(0xe000, 0);
    m.cpu_write(0xe001, 0);
    m.cpu_write(0xc001, 0); // sets counter bit 7, but cannot re-arm reload yet
    rise(&mut *m, 4);
    assert!(!m.irq());
    m.cpu_write(0xc001, 0);
    rise(&mut *m, 4);
    assert!(m.irq());
    bank(&mut *m, 6, 5);
    m.reset(false);
    assert!(!m.irq());
    assert_eq!(prg(&mut *m), [0, 1, 14, 15]);
    rise(&mut *m, 4);
    assert!(!m.irq());
}

#[test]
fn txsrom_routes_raw_chr_bit_seven_to_ciram() {
    let mut m = board(118, 0, 4, 4);
    bank(&mut *m, 0, 0x82);
    bank(&mut *m, 1, 4);
    bank(&mut *m, 2, 6);
    bank(&mut *m, 3, 0x87);
    bank(&mut *m, 4, 0x88);
    bank(&mut *m, 5, 9);
    m.ppu_write(0x2000, 11); // CIRAM page 1
    m.ppu_write(0x2800, 22); // CIRAM page 0
    assert_eq!(m.ppu_read(0x2400), 11);
    assert_eq!(m.ppu_read(0x3000), 22);
    m.cpu_write(0x8000, 0x80);
    m.cpu_write(0xa000, 0);
    assert_eq!(
        [0x2000, 0x2400, 0x2800, 0x2c00].map(|a| m.ppu_read(a)),
        [22, 11, 11, 22]
    );
    assert_eq!(chr(&mut *m), [6, 7, 8, 9, 2, 3, 4, 5]);
    m.cpu_write(0xe001, 0);
    rise(&mut *m, 4);
    assert!(m.irq());
}

#[test]
fn tqrom_ram_and_rom_coexist_across_chr_inversion() {
    let mut m = board(119, 0, 4, 8);
    bank(&mut *m, 0, 0xc5); // RAM pages 4/5
    bank(&mut *m, 2, 4); // ROM page 4
    m.ppu_write(0x0008, 0xaa);
    m.ppu_write(0x0408, 0xbb);
    m.ppu_write(0x1008, 0xee);
    assert_eq!(m.ppu_read(0x1008), 4);
    bank(&mut *m, 0x82, 0x4d); // RAM page 5 on both sides of the PPU
    assert_eq!(m.ppu_read(8), 0xbb);
    assert_eq!(m.ppu_peek(0x1008), 0xaa);
    bank(&mut *m, 0x82, 0x84);
    assert_eq!(m.ppu_read(8), 4);
    m.ppu_write(0x2008, 0x77);
    assert_eq!(m.ppu_read(0x2008), 0x77);
}

#[test]
fn dxrom_masks_bank_lines_and_ignores_mmc3_controls() {
    let mut m = board(206, 0, 16, 16);
    bank(&mut *m, 0xc6, 0x14);
    bank(&mut *m, 0xc2, 0x46);
    m.cpu_write(0xa000, 0);
    m.cpu_write(0xe001, 0);
    rise(&mut *m, 4);
    assert!(!m.irq());
    assert_eq!(prg(&mut *m), [4, 1, 30, 31]);
    assert_eq!(m.ppu_read(0x1000), 6);
    assert_eq!(m.base().mirroring, Mirroring::Horizontal);
    let mut fixed = board(206, 1, 2, 1);
    bank(&mut *fixed, 6, 3);
    assert_eq!(prg(&mut *fixed), [0, 1, 2, 3]);
}

/// An iNES 1.0 (not NES 2.0) mapper 4 image with CHR RAM and a battery.
fn ines1_mmc3(prg_16k: u8) -> Box<dyn Mapper> {
    let mut img = image(4, 0, prg_16k, 0);
    img[6] |= 2;
    img[7] &= 0xf0;
    img[8..16].fill(0);
    create(&parse(&img).unwrap()).unwrap()
}

#[test]
fn ines1_mmc3_gets_the_chinese_translation_compatibility_behaviour() {
    let mut m = ines1_mmc3(64); // 1 MiB PRG
    // $A001 is ignored: the RAM stays on and writable after "disable" and "protect".
    m.cpu_write(0xa001, 0x40);
    m.cpu_write(0x6000, 0x5a);
    assert_eq!(m.cpu_read(0x6000, 0), 0x5a);
    // 4 KiB of extra RAM at $5000-$5FFF, outside the battery-backed 8 KiB.
    m.cpu_write(0x5c42, 0xa5);
    assert_eq!(m.cpu_read(0x5c42, 0), 0xa5);
    assert_eq!(m.battery_ram().map(<[u8]>::len), Some(0x2000));
    // Bit 2 of $5000 moves the switchable banks to the upper 512 KiB; the fixed ones stay last.
    bank(&mut *m, 6, 3);
    bank(&mut *m, 7, 5);
    assert_eq!(prg(&mut *m), [3, 5, 126, 127]);
    m.cpu_write(0x5000, 4);
    assert_eq!(prg(&mut *m), [67, 69, 126, 127]);
    // Full 8-bit bank numbers also reach the upper half.
    m.cpu_write(0x5000, 0);
    bank(&mut *m, 6, 0x50);
    assert_eq!(prg(&mut *m)[0], 0x50);
    // The extra RAM and the register survive a save state.
    m.cpu_write(0x5000, 4);
    let state = m.save_state();
    m.cpu_write(0x5c42, 0);
    m.cpu_write(0x5000, 0);
    m.load_state(&state).unwrap();
    assert_eq!((m.cpu_read(0x5c42, 0), prg(&mut *m)[1]), (0xa5, 69));
}

#[test]
fn ines1_mmc3_compatibility_leaves_512k_and_smaller_banking_alone() {
    let mut m = ines1_mmc3(32); // 512 KiB PRG
    bank(&mut *m, 6, 0x45); // the real chip ignores the top two bits
    m.cpu_write(0x5000, 4);
    assert_eq!(prg(&mut *m), [5, 1, 62, 63]);
}

#[test]
fn nes2_mmc3_keeps_the_real_chips_ram_protection_and_open_bus() {
    let mut img = image(4, 0, 64, 0);
    img[10] = 7; // 8 KiB PRG RAM
    let mut m = create(&parse(&img).unwrap()).unwrap();
    m.cpu_write(0xa001, 0x80);
    m.cpu_write(0x6000, 0x5a);
    assert_eq!(m.cpu_read(0x6000, 0xee), 0x5a);
    m.cpu_write(0xa001, 0x00);
    assert_eq!(m.cpu_read(0x6000, 0xee), 0xee);
    m.cpu_write(0x5c42, 0xa5);
    assert_eq!(m.cpu_read(0x5c42, 0xee), 0xee);
    bank(&mut *m, 6, 3);
    m.cpu_write(0x5000, 4);
    assert_eq!(prg(&mut *m)[0], 3);
}

#[test]
fn ines1_mmc3_with_a_512k_plus_128k_image_mirrors_the_small_chip_upward() {
    let mut m = ines1_mmc3(40); // 640 KiB = 80 pages
    bank(&mut *m, 6, 0x40);
    bank(&mut *m, 7, 0x7c);
    assert_eq!(prg(&mut *m), [64, 76, 78, 79]);
    bank(&mut *m, 6, 0x3f);
    assert_eq!(prg(&mut *m)[0], 63);
}

#[test]
fn mmc1_images_between_256k_and_512k_fix_the_physically_last_bank() {
    let mut m = board(1, 0, 18, 0); // 288 KiB: a 256 KiB game plus 32 KiB added by a hack
    assert_eq!(prg(&mut *m), [0, 1, 34, 35]);
    let mut surom = board(1, 0, 32, 0); // 512 KiB SUROM keeps its outer-bank wiring
    assert_eq!(prg(&mut *surom), [0, 1, 30, 31]);
}
