//! What a game saves must reach the save file, whatever its header says.
use super::*;
use crate::BatteryFit;

/// An iNES 1.0 image, which has nothing but the battery bit to say about saves.
fn ines1(mapper: u16, prg: u8, chr: u8, battery: bool) -> Vec<u8> {
    let mut bytes = image(mapper, 0, prg, chr);
    bytes[6] |= u8::from(battery) << 1;
    bytes[7] &= 0xf0;
    bytes[8..16].fill(0);
    bytes
}

/// The board for `bytes` as if it were the game with this checksum.
fn known(bytes: &[u8], crc32: u32) -> Box<dyn Mapper> {
    let mut info = parse(bytes).unwrap();
    info.crc32 = crc32;
    crate::db::apply(&mut info, crc32);
    create(&info).unwrap()
}

fn saved_len(m: &dyn Mapper) -> Option<usize> {
    m.battery_ram().map(<[u8]>::len)
}

#[test]
fn an_eeprom_is_saved_even_if_the_header_has_no_battery() {
    // Dragon Ball Z II, III and Gaiden, Rokudenashi Blues; and mapper 159's X24C01.
    for (mapper, size) in [(16, 256), (159, 128)] {
        let m = create(&parse(&ines1(mapper, 16, 32, false)).unwrap()).unwrap();
        assert_eq!(saved_len(&*m), Some(size), "mapper {mapper}");
    }
    // The FCG boards have none, and NES 2.0 says so.
    assert_eq!(saved_len(&*board(16, 4, 16, 32)), None);
}

#[test]
fn games_whose_dump_lacks_the_battery_bit_are_known() {
    let m = known(&ines1(1, 32, 0, false), 0x2dd7_1acb); // Dragon Quest IV
    assert_eq!(saved_len(&*m), Some(0x2000));
    let m = known(&ines1(4, 16, 16, false), 0x6755_5417); // Gachapon Senshi 4
    assert_eq!(saved_len(&*m), Some(0x2000));
    let m = known(&ines1(80, 8, 16, false), 0x10b0_f8b0); // Taito Grand Prix
    assert_eq!(saved_len(&*m), Some(128));
    let mut m = known(&ines1(19, 8, 16, false), 0x0c17_92da); // Famista '90
    m.cpu_write(0xf800, 0x05);
    m.cpu_write(0x4800, 0x77);
    assert_eq!(m.battery_ram().unwrap().iter().filter(|&&b| b == 0x77).count(), 1);
    // Anything else keeps what its header says.
    let m = known(&ines1(1, 32, 0, false), 0x2dd7_1acc);
    assert_eq!(saved_len(&*m), None);
}

/// Some MMC1A games write the bit that switches the MMC1B's RAM off. A
/// battery we only know from the list says nothing about the chip.
#[test]
fn a_battery_from_the_list_does_not_bring_the_mmc1b_ram_switch() {
    let mut m = known(&ines1(1, 8, 1, false), 0x9e35_6267); // Morita Kazuro no Shougi, first MMC1
    write_mmc1(&mut *m, 0xe000, 0x10);
    m.cpu_write(0x6000, 0x5a);
    assert_eq!(m.cpu_read(0x6000, 0), 0x5a);
    let mut m = known(&ines1(1, 8, 1, true), 0);
    write_mmc1(&mut *m, 0xe000, 0x10);
    assert_eq!(m.cpu_read(0x6000, 0xee), 0xee);
}

/// Koei's strategy games on SOROM work in one RAM chip and save in the other.
#[test]
fn sorom_games_with_an_old_header_keep_work_and_save_ram_apart() {
    let bytes = ines1(1, 16, 0, true);
    let mut m = known(&bytes, 0x2225_c20f); // Genghis Khan
    write_mmc1(&mut *m, 0xa000, 8);
    m.cpu_write(0x6000, 0x11); // the save
    write_mmc1(&mut *m, 0xa000, 0);
    m.cpu_write(0x6000, 0x22); // the game goes on
    assert_eq!((saved_len(&*m), m.battery_ram().unwrap()[0]), (Some(0x2000), 0x11));
    write_mmc1(&mut *m, 0xa000, 8);
    assert_eq!(m.cpu_read(0x6000, 0), 0x11);
}

/// SZROM has CHR ROM on the lower CHR lines and its RAM bank on the highest.
#[test]
fn szrom_selects_its_ram_with_bit_four() {
    let mut nes2 = image(1, 0, 8, 2);
    nes2[6] |= 2;
    nes2[10] = 0x77;
    for mut m in [known(&ines1(1, 8, 2, true), 0x6377_cb75), create(&parse(&nes2).unwrap()).unwrap()] {
        write_mmc1(&mut *m, 0xa000, 0x10);
        m.cpu_write(0x6000, 0x11);
        write_mmc1(&mut *m, 0xa000, 0x02);
        m.cpu_write(0x6000, 0x22);
        write_mmc1(&mut *m, 0xa000, 0x08); // CHR ROM only
        assert_eq!(m.cpu_read(0x6000, 0), 0x22);
        assert_eq!(m.battery_ram().unwrap()[0], 0x11);
    }
}

/// Up to v0.4.0 these games had one bank, seen through every bank number.
#[test]
fn games_with_more_ram_than_before_accept_old_saves_and_states() {
    for (crc32, prg, chr, banks) in
        [(0x2225_c20f, 16, 0, 2), (0x6377_cb75, 8, 2, 2), (0xc955_6b36, 32, 0, 4), (0xc3de_7c69, 16, 0, 4)]
    {
        let bytes = ines1(1, prg, chr, true);
        let mut old = create(&parse(&bytes).unwrap()).unwrap();
        write_mmc1(&mut *old, 0xe000, 3);
        old.cpu_write(0x6000, 0x42);
        old.cpu_write(0x7fff, 0x43);
        let (file, state) = (old.battery_ram().unwrap().to_vec(), old.save_state());
        assert_eq!(file.len(), 0x2000);

        let bank_bits = if chr != 0 { 0x10 } else { 0x08 };
        let seen = |m: &mut dyn Mapper| {
            let first = [m.cpu_read(0x6000, 0), m.cpu_read(0x7fff, 0)];
            write_mmc1(m, 0xa000, bank_bits);
            assert_eq!([m.cpu_read(0x6000, 0), m.cpu_read(0x7fff, 0)], first, "{crc32:08x}");
            write_mmc1(m, 0xa000, 0);
            first
        };
        let mut m = known(&bytes, crc32);
        m.load_state(&state).unwrap();
        assert_eq!(m.base().prg_ram.len(), banks * 0x2000);
        assert_eq!(m.cpu_read(0x8000, 0), old.cpu_read(0x8000, 0));
        assert_eq!(seen(&mut *m), [0x42, 0x43]);

        // The battery file: mirrored if it stands for all banks, and just the
        // battery's chip on the boards with two.
        let mut m = known(&bytes, crc32);
        let fit = m.load_battery_ram(&file);
        assert_eq!(fit, if banks == 4 { BatteryFit::Partial } else { BatteryFit::Exact });
        assert_eq!(m.battery_ram().unwrap()[..0x2000], file);
        if banks == 4 {
            assert_eq!(seen(&mut *m), [0x42, 0x43]);
        }
        // Its own files fit exactly.
        let file = m.battery_ram().unwrap().to_vec();
        assert_eq!(m.load_battery_ram(&file), BatteryFit::Exact);
        let state = m.save_state();
        m.load_state(&state).unwrap();
        assert!(m.save_state() == state);
    }
}

/// "Games with 16K PRG-RAM only battery-save the first 8K" (NESdev wiki, MMC5).
#[test]
fn etrom_saves_its_first_ram_chip() {
    let mut bytes = image(5, 0, 16, 16);
    bytes[6] |= 2;
    bytes[10] = 0x77; // 8 KiB with and 8 KiB without a battery
    let mut m = create(&parse(&bytes).unwrap()).unwrap();
    m.cpu_write(0x5102, 2);
    m.cpu_write(0x5103, 1);
    for (bank, value) in [(4, 0x22), (0, 0x11)] {
        m.cpu_write(0x5113, bank);
        m.cpu_write(0x6000, value);
    }
    assert_eq!((saved_len(&*m), m.battery_ram().unwrap()[0]), (Some(0x2000), 0x11));
}

/// The X1-017 has 5 KiB, a size that a NES 2.0 header cannot give.
#[test]
fn the_whole_ram_of_a_taito_x1_017_is_saved() {
    for size in [6, 7] {
        let mut bytes = image(82, 0, 8, 16);
        bytes[6] |= 2;
        bytes[10] = size << 4;
        let m = create(&parse(&bytes).unwrap()).unwrap();
        assert_eq!(saved_len(&*m), Some(5120));
    }
}

/// Up to v0.4.0 a header with 16 KiB gave SXROM games two banks, chosen by the
/// same register bit as on SOROM. SXROM's four are chosen by two others.
#[test]
fn old_two_bank_sxrom_keeps_the_same_ram_at_each_chr_selection() {
    let mut bytes = ines1(1, 32, 0, true);
    bytes[8] = 2;
    let mut old = create(&parse(&bytes).unwrap()).unwrap();
    for (pins, value) in [(0, 0x11), (8, 0x22)] {
        write_mmc1(&mut *old, 0xa000, pins);
        old.cpu_write(0x6000, value);
    }
    let (file, state) = (old.battery_ram().unwrap().to_vec(), old.save_state());
    assert_eq!(file.len(), 0x4000);
    let seen = |m: &mut dyn Mapper| {
        [0, 4, 8, 12].map(|pins| {
            write_mmc1(m, 0xa000, pins);
            m.cpu_read(0x6000, 0)
        })
    };
    assert_eq!(seen(&mut *old), [0x11, 0x11, 0x22, 0x22]);

    let mut m = known(&bytes, 0xc955_6b36);
    assert_eq!(m.load_battery_ram(&file), BatteryFit::Partial);
    assert_eq!(seen(&mut *m), [0x11, 0x11, 0x22, 0x22], "the file");
    let mut m = known(&bytes, 0xc955_6b36);
    m.load_state(&state).unwrap();
    assert_eq!(m.cpu_read(0x6000, 0), 0x22);
    assert_eq!(seen(&mut *m), [0x11, 0x11, 0x22, 0x22], "the state");
}

/// An import in the middle of a write to the EEPROM: the bytes that wait
/// for the stop condition belong to the game before it.
#[test]
fn an_import_ends_a_write_to_the_eeprom() {
    let mut m = create(&parse(&ines1(16, 16, 32, false)).unwrap()).unwrap();
    let lines = |m: &mut dyn Mapper, values: &[u8]| values.iter().for_each(|&value| m.cpu_write(0x800d, value));
    let start = |m: &mut dyn Mapper| lines(m, &[0x40, 0x60, 0x20, 0x00]);
    let send = |m: &mut dyn Mapper, byte: u8| {
        for bit in (0..8).rev() {
            let data = (byte >> bit & 1) << 6;
            lines(m, &[data, data | 0x20, data]);
        }
        lines(m, &[0x40, 0x60, 0x40]);
    };
    let stop = |m: &mut dyn Mapper| lines(m, &[0x00, 0x20, 0x60]);
    start(&mut *m);
    for byte in [0xa0, 0x00, 0x11] {
        send(&mut *m, byte);
    }
    stop(&mut *m);
    assert_eq!(m.battery_ram().unwrap()[0], 0x11, "the test can write");
    start(&mut *m);
    for byte in [0xa0, 0x00, 0x22] {
        send(&mut *m, byte);
    }
    let len = m.battery_ram().unwrap().len();
    assert_eq!(m.load_battery_ram(&vec![0x77; len]), BatteryFit::Exact);
    m.reset(true);
    stop(&mut *m);
    assert!(m.battery_ram().unwrap().iter().all(|&byte| byte == 0x77), "{:02x?}", &m.battery_ram().unwrap()[..4]);
}
