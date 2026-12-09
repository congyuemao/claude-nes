use super::*;

fn bank_reg(m: &mut dyn Mapper, select: u8, data: u8) {
    m.cpu_write(0x8000, select);
    m.cpu_write(0x8001, data);
}

#[test]
fn pal_zz_confines_switched_and_fixed_banks_to_the_selected_game() {
    let mut m = board(37, 0, 16, 32);
    bank_reg(&mut *m, 6, 0x1b);
    bank_reg(&mut *m, 2, 0xb4);
    for (outer, first, penultimate, pattern) in [
        (0, 3, 6, 0x34),
        (1, 3, 6, 0x34),
        (2, 3, 6, 0x34),
        (3, 11, 14, 0x34),
        (4, 27, 30, 0xb4),
        (5, 27, 30, 0xb4),
        (6, 27, 30, 0xb4),
        (7, 27, 30, 0xb4),
    ] {
        m.cpu_write(0xa001, 0x80);
        m.cpu_write(0x7fff, outer);
        m.cpu_write(0xa001, 0xc0);
        m.cpu_write(0x6000, outer ^ 7); // write protected
        m.cpu_write(0x8000, 0);
        assert_eq!(m.cpu_peek(0x8000), first);
        assert_eq!(m.cpu_peek(0xe000), penultimate + 1);
        assert_eq!(m.ppu_peek(0x1000), pattern);
        m.cpu_write(0x8000, 0xc0);
        assert_eq!(m.cpu_peek(0x8000), penultimate);
        assert_eq!(m.cpu_peek(0xc000), first);
        assert_eq!(m.ppu_peek(0), pattern);
        assert_eq!(m.cpu_read(0x7fff, 0x5a), 0x5a);
    }
    // Block 7 forces A16 high even when the inner bank selects its low half.
    bank_reg(&mut *m, 6, 1);
    assert_eq!(m.cpu_peek(0x8000), 25);
    m.reset(true);
    assert_eq!(m.cpu_peek(0x8000), 1);
}

#[test]
fn nes_qj_outer_bit_selects_both_128k_chips_through_the_ram_enable() {
    let mut m = board(47, 0, 16, 32);
    bank_reg(&mut *m, 7, 0x36);
    bank_reg(&mut *m, 2, 0xfe);
    m.cpu_write(0x6100, 1);
    assert_eq!(prg(&mut *m), [0, 6, 14, 15]);
    assert_eq!(m.ppu_peek(0x1000), 0x7e);
    m.cpu_write(0xa001, 0x80);
    m.cpu_write(0x7abc, 0xff);
    assert_eq!(prg(&mut *m), [16, 22, 30, 31]);
    assert_eq!(m.ppu_peek(0x1000), 0xfe);
    assert_eq!(m.cpu_read(0x6100, 0x55), 0x55);
    m.cpu_write(0x6000, 0xfe);
    assert_eq!(m.cpu_peek(0xe000), 15);
}

#[test]
fn mapper189_prg_latch_ignores_mmc3_prg_registers_but_keeps_chr_and_irq() {
    let mut m = board(189, 0, 8, 8);
    for value in [0x20, 2, 0x22] {
        m.cpu_write(0x4120, value);
        bank_reg(&mut *m, 0x46, 7);
        bank_reg(&mut *m, 0x47, 3);
        bank_reg(&mut *m, 0x82, 31);
        assert_eq!(prg(&mut *m), [8, 9, 10, 11]);
        assert_eq!(m.ppu_peek(0), 31);
    }
    m.cpu_write(0xe001, 0);
    for _ in 0..4 {
        m.cpu_clock();
    }
    m.ppu_bus_address(0x1000);
    assert!(m.irq());
}

#[test]
fn thunder_warrior_uses_the_original_txc_decode_and_irq_less_chip() {
    for crc in [0x3eea_372e, 0x1570_a0c8] {
        let mut i = info(189, 0, 8, 16);
        i.crc32 = crc;
        let mut m = create(&i).unwrap();
        m.cpu_write(0x4120, 0x12);
        for ignored in [0x4020, 0x4220, 0x6120] {
            m.cpu_write(ignored, 0);
        }
        bank_reg(&mut *m, 6, 3);
        assert_eq!(prg(&mut *m), [4, 5, 6, 7]);
        bank_reg(&mut *m, 2, 15);
        assert_eq!(m.ppu_peek(0x1000), 15);
        m.cpu_write(0xe001, 0);
        for _ in 0..4 {
            m.cpu_clock();
        }
        m.ppu_bus_address(0x1000);
        assert!(!m.irq());
    }
}

#[test]
fn nwc_unlock_and_both_prg_chips_share_the_mmc1_serial_port() {
    let mut m = board(105, 0, 16, 0);
    write_mmc1(&mut *m, 0xe000, 5);
    write_mmc1(&mut *m, 0xa000, 0x1e); // high alone can't unlock the board
    assert_eq!(prg(&mut *m), [0, 1, 2, 3]);
    write_mmc1(&mut *m, 0xa000, 0x0e);
    assert_eq!(prg(&mut *m), [0, 1, 2, 3]);
    write_mmc1(&mut *m, 0xa000, 0x16); // low -> high, first chip 32 KiB bank 3
    assert_eq!(prg(&mut *m), [12, 13, 14, 15]);
    m.cpu_write(0x6010, 0x5a);
    assert_eq!(m.cpu_read(0x6010, 0), 0x5a);
    write_mmc1(&mut *m, 0xa000, 0x18);
    for (control, pages) in [
        (0x0e, [26, 27, 30, 31]),
        (0x0a, [16, 17, 26, 27]),
        (2, [24, 25, 26, 27]),
    ] {
        write_mmc1(&mut *m, 0x8000, control);
        assert_eq!(prg(&mut *m), pages);
        assert_eq!(m.base().mirroring, Mirroring::Vertical);
    }
    write_mmc1(&mut *m, 0xe000, 0x15);
    assert_eq!(m.cpu_read(0x6010, 0xef), 0xef);
    m.ppu_write(0x0123, 0x66);
    m.ppu_write(0x1123, 0xaa);
    write_mmc1(&mut *m, 0xc000, 7);
    write_mmc1(&mut *m, 0x8000, 0x1e);
    m.ppu_bus_address(0x1000);
    assert_eq!((m.ppu_peek(0x0123), m.ppu_peek(0x1123)), (0x66, 0xaa));
    m.reset(true);
    assert_eq!(prg(&mut *m), [0, 1, 2, 3]);
}

#[test]
fn maxi15_reads_return_old_rom_data_then_latch_and_lock() {
    let mut i = info(234, 0, 32, 64);
    i.prg_rom[0x7f80] = 0x40; // mode only: outer register stays writable
    i.prg_rom[0x7f9f] = 0xc3;
    let mut m = create(&i).unwrap();
    assert_eq!(m.cpu_peek(0xff9f), 0xc3);
    assert_eq!(m.cpu_peek(0x8000), 0);
    assert_eq!(m.cpu_read(0xff80, 0), 0x40);
    assert_eq!(m.cpu_read(0xff9f, 0), 0xc3); // NINA mode: block 2/3
    assert_eq!(m.cpu_peek(0x8000), 8);
    assert_eq!(m.base().mirroring, Mirroring::Horizontal);
    m.cpu_read(0xff80, 0); // locked
    m.base_mut().prg_rom[2 * 0x8000 + 0x7ff7] = 0x71;
    assert_eq!(m.cpu_read(0xfff7, 0), 0x71);
    assert_eq!(m.cpu_peek(0x8000), 12);
    assert_eq!(m.ppu_peek(0), 15 * 8);
    m.cpu_read(0xfff8, 0);
    assert_eq!(m.cpu_peek(0x8000), 12);
    m.reset(true);
    m.base_mut().prg_rom[0x7f80] = 3;
    m.cpu_write(0xff80, 0x82); // 0x82 & 3: CNROM block 2, vertical
    m.base_mut().prg_rom[2 * 0x8000 + 0x7fe8] = 0x71;
    m.cpu_read(0xffe8, 0);
    assert_eq!(m.cpu_peek(0x8000), 8);
    assert_eq!(m.ppu_peek(0), 11 * 8);
    assert_eq!(m.base().mirroring, Mirroring::Vertical);
}

#[test]
fn maxi15_selects_the_second_rom_pair_and_floats_missing_chips() {
    // The three-chip release has a second PRG chip and no second CHR chip.
    let mut i = info(234, 0, 64, 64);
    i.prg_rom[0x7f80] = 0x20;
    i.prg_rom[0x7f81] = 0x30;
    let mut m = create(&i).unwrap();
    m.cpu_read(0xff80, 0);
    assert_eq!(m.cpu_read(0x8000, 0xaa), 64);
    assert_eq!(m.ppu_read(0x03a5), 0xa5);
    m.reset(false);
    m.cpu_read(0xff81, 0);
    assert_eq!(m.cpu_read(0x8000, 0xaa), 0xaa);
    m.ppu_write(0x2200, 0x55);
    assert_eq!(m.ppu_read(0x2200), 0x55);
}

#[test]
fn racermate_banks_ram_and_gates_battery_access_on_irq_reset_release() {
    let mut m = board(168, 0, 4, 0);
    m.ppu_write(0x30, 0x33);
    m.cpu_write(0xbfff, 0x8b);
    assert_eq!(prg(&mut *m), [4, 5, 6, 7]);
    assert_eq!(m.base().mirroring, Mirroring::Vertical);
    m.ppu_write(0x1030, 0x55); // protected
    for _ in 0..1023 {
        m.cpu_clock();
    }
    assert!(!m.irq());
    m.cpu_clock();
    assert!(m.irq());
    for _ in 0..1024 {
        m.cpu_clock();
    }
    assert!(!m.irq());
    m.cpu_write(0xf000, 4); // delivered boards use D2, independent of A7
    for _ in 0..1024 {
        m.cpu_clock();
    }
    assert!(!m.irq());
    m.cpu_write(0xf080, 0);
    assert_eq!(m.ppu_read(0x1030), 0);
    m.ppu_write(0x1030, 0x77);
    assert_eq!(m.battery_ram().unwrap()[0x3030], 0x77);
    m.cpu_write(0x8000, 0);
    assert_eq!(m.ppu_read(0x1030), 0x33);
    m.cpu_write(0x8000, 11);
    assert_eq!(m.ppu_read(0x1030), 0x77);
    for _ in 0..1024 {
        m.cpu_clock();
    }
    assert!(m.irq());
    m.cpu_write(0xc001, 4);
    assert!(!m.irq());
    m.reset(false);
    m.cpu_write(0x8000, 11);
    assert_eq!(m.ppu_read(0x1030), 0x30); // SRAM is protected again
    m.cpu_write(0xf080, 0xff);
    m.cpu_write(0xf000, 0);
    assert_eq!(m.ppu_read(0x1030), 0x77);
}

#[test]
fn tc112_decodes_three_chr_windows_one_prg_window_and_mirroring() {
    let mut m = board(193, 0, 8, 16);
    m.cpu_write(0x7ff8, 0x17);
    m.cpu_write(0x7ff9, 0x21);
    m.cpu_write(0x6002, 0x33);
    m.cpu_write(0x6003, 5);
    m.cpu_write(0x6007, 6); // unused register
    assert_eq!(prg(&mut *m), [5, 13, 14, 15]);
    assert_eq!(chr(&mut *m), [20, 21, 22, 23, 32, 33, 50, 51]);
    m.cpu_write(0x7ffc, 0);
    assert_eq!(m.base().mirroring, Mirroring::Vertical);
    m.cpu_write(0x6004, 1);
    assert_eq!(m.base().mirroring, Mirroring::Horizontal);
    assert_eq!(m.cpu_read(0x6003, 0x7a), 0x7a);
    let mut i = info(193, 0, 8, 16);
    i.crc32 = 0x638d_bc52; // War in the Gulf
    let mut strapped = create(&i).unwrap();
    strapped.cpu_write(0x6004, 1);
    assert_eq!(strapped.base().mirroring, Mirroring::Vertical);
}

#[test]
fn tengen_800037_routes_the_live_chr_pin_to_both_nametable_ranges() {
    let mut m = board(158, 0, 8, 16);
    bank_reg(&mut *m, 0x20, 3);
    bank_reg(&mut *m, 0x28, 0x85);
    bank_reg(&mut *m, 0x21, 0x86);
    bank_reg(&mut *m, 0x29, 8);
    bank_reg(&mut *m, 0x22, 0x89);
    m.cpu_write(0xa000, 0); // MMC3-style mirroring output is disconnected
    assert_eq!(&chr(&mut *m)[..5], &[3, 5, 6, 8, 9]);
    m.ppu_write(0x2003, 0x11);
    m.ppu_write(0x2403, 0x22);
    assert_eq!(m.ppu_read(0x2803), 0x22);
    assert_eq!(m.ppu_read(0x2c03), 0x11);
    m.ppu_write(0x3003, 0x44);
    assert_eq!(m.ppu_peek(0x2403), 0x44);
    m.cpu_write(0x8000, 0xa0);
    assert_eq!(m.ppu_peek(0x2003), 0x44);
    assert_eq!(m.ppu_peek(0x3003), 0x11);
    m.cpu_write(0x8000, 0);
    assert_eq!(m.ppu_peek(0x2403), 0x11); // 2 KiB R0 pair
    assert_eq!(m.ppu_peek(0x2c03), 0x44); // 2 KiB R1 pair
}

#[test]
fn agci_bus_conflict_samples_rom_d0_even_when_the_cpu_drives_zero() {
    let mut m = board(144, 0, 4, 8);
    m.base_mut().prg_rom[0] = 0x35;
    m.cpu_write(0x8000, 0x60); // result 0x21
    assert_eq!((m.cpu_peek(0x8000), m.ppu_peek(0)), (4, 16));
    m.cpu_write(0x8000, 0xff); // ROM bank 1 now drives 0x04
    assert_eq!((m.cpu_peek(0x8001), m.ppu_peek(0)), (0, 0));
}

#[test]
fn sachen_8259a_chr_wiring_simple_mode_and_chr_ram_variant() {
    let write = |m: &mut dyn Mapper, reg, val| {
        m.cpu_write(0x6100, reg);
        m.cpu_write(0x7fff, val);
    };
    let mut m = board(141, 0, 16, 32);
    for (reg, val) in [(4, 3), (0, 1), (1, 2), (2, 3), (3, 4), (5, 6), (7, 4)] {
        write(&mut *m, reg, val);
    }
    assert_eq!(prg(&mut *m), [24, 25, 26, 27]);
    assert_eq!(chr(&mut *m), [100, 101, 106, 107, 108, 109, 114, 115]);
    m.ppu_write(0x2000, 1);
    m.ppu_write(0x2400, 2);
    assert_eq!(
        [0x2000, 0x2400, 0x2800, 0x2c00].map(|a| m.ppu_read(a)),
        [1, 2, 2, 2]
    );
    write(&mut *m, 7, 7);
    assert_eq!(m.base().mirroring, Mirroring::Vertical);
    assert_eq!(chr(&mut *m), [100, 101, 102, 103, 100, 101, 102, 103]);
    let mut ram = board(141, 0, 2, 0);
    ram.ppu_write(0x1234, 0x42);
    write(&mut *ram, 2, 7);
    write(&mut *ram, 7, 1);
    assert_eq!(ram.ppu_peek(0x1234), 0x42);
}

#[test]
fn karaoke_studio_switches_between_the_base_unit_and_the_song_cartridge() {
    // 256 KiB: base unit banks 0-7, song cartridge banks 8-15 (8 KiB pages ×2).
    let mut m = board(188, 0, 16, 0);
    assert_eq!(prg(&mut *m), [16, 17, 14, 15], "power on: first song bank");
    m.cpu_write(0x8000, 0x13);
    assert_eq!(prg(&mut *m), [6, 7, 14, 15], "bit 4: base unit bank 3");
    m.cpu_write(0xc000, 0x02);
    assert_eq!(prg(&mut *m), [20, 21, 14, 15], "song cartridge bank 2");
    assert_eq!(m.cpu_read(0x6000, 0xa0), 3, "microphone idle");
    // Base unit alone: power on shows its last bank.
    let mut base = board(188, 0, 8, 0);
    assert_eq!(prg(&mut *base), [14, 15, 14, 15]);
}
