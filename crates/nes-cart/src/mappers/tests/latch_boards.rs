use super::*;

// Expected values are the identifiers in the first 8 KiB PRG and 1 KiB CHR
// page in each window. $9FFF is a conflict-safe byte in the test ROM.
#[test]
fn discrete_registers_select_the_wired_prg_and_chr_banks() {
    for (id, addr, data, lo, hi, chr_lo, chr_hi) in [
        (38, 0x7000, 0x0e, 8, 10, 24, 28),
        (70, 0x9fff, 0x35, 6, 62, 40, 44),
        (78, 0x9fff, 0x5b, 6, 62, 40, 44),
        (86, 0x6000, 0x61, 8, 10, 40, 44),
        (89, 0x9fff, 0xbd, 6, 62, 104, 108),
        (97, 0x9fff, 0x83, 62, 6, 0, 4),
        (101, 0x6000, 5, 0, 2, 40, 44),
        (107, 0x8000, 5, 8, 10, 40, 44),
        (113, 0x4100, 0xdc, 12, 14, 96, 100),
        (133, 0x4100, 6, 4, 6, 16, 20),
        (145, 0x4100, 0x80, 0, 2, 8, 12),
        (146, 0x4100, 0x0d, 4, 6, 40, 44),
        (148, 0x9fff, 0x0b, 4, 6, 24, 28),
        (149, 0x9fff, 0x80, 0, 2, 8, 12),
        (152, 0x9fff, 0xb6, 6, 62, 48, 52),
        (177, 0x8000, 0x25, 20, 22, 0, 4),
        (179, 0x5000, 0x06, 12, 14, 0, 4),
        (184, 0x6000, 0x21, 0, 2, 4, 24),
        (240, 0x4020, 0x35, 12, 14, 40, 44),
    ] {
        let mut m = board(id, 0, 32, 16);
        m.cpu_write(addr, data);
        assert_eq!(
            [
                m.cpu_peek(0x8000),
                m.cpu_peek(0xc000),
                m.ppu_peek(0),
                m.ppu_peek(0x1000)
            ],
            [lo, hi, chr_lo, chr_hi],
            "mapper {id}"
        );
    }
}

#[test]
fn jaleco_78_mirroring_submappers_and_jf17_jf19_command_edges() {
    for (sub, lower, upper) in [
        (1, Mirroring::SingleScreenA, Mirroring::SingleScreenB),
        (3, Mirroring::Horizontal, Mirroring::Vertical),
    ] {
        let mut m = board(78, sub, 8, 2);
        m.cpu_write(0x9fff, 0);
        assert_eq!(m.base().mirroring, lower);
        m.cpu_write(0x9fff, 8);
        assert_eq!(m.base().mirroring, upper);
    }
    for (id, slot) in [(72, 0x8000), (92, 0xc000)] {
        let mut m = board(id, 0, 16, 16);
        m.cpu_write(0x9fff, 0xc3);
        m.cpu_write(0x9fff, 0xc4);
        assert_eq!((m.cpu_peek(slot), m.ppu_peek(0)), (6, 24));
        m.cpu_write(0x9fff, 0);
        m.cpu_write(0x9fff, 0x45);
        assert_eq!((m.cpu_peek(slot), m.ppu_peek(0)), (6, 40));
    }
}

#[test]
fn oeka_kids_nametable_edges_and_sunsoft2_chr_enable() {
    let mut m = board(96, 0, 8, 0);
    m.cpu_write(0x9fff, 2);
    assert_eq!(m.cpu_peek(0x8000), 8);
    for p in 0..4 {
        m.ppu_bus_address(0);
        m.ppu_bus_address(0x2000 | (p << 8));
        m.ppu_write(0, p as u8 + 10);
    }
    assert_eq!(m.ppu_read(0x1000), 13); // fixed page 3
    m.ppu_bus_address(0);
    m.ppu_bus_address(0x2100);
    m.ppu_bus_address(0x2200);
    assert_eq!(m.ppu_read(0), 11);
    let mut m = board(93, 0, 8, 0);
    m.cpu_write(0x9fff, 0x31);
    m.ppu_write(0x40, 0x62);
    assert_eq!(m.cpu_peek(0x8000), 6);
    m.cpu_write(0x9fff, 0);
    m.ppu_write(0x40, 1);
    m.cpu_write(0x9fff, 1);
    assert_eq!(m.ppu_read(0x40), 0x62);
}

#[test]
fn irem_chr_rom_and_six_kib_ram_and_daou_chr_register_pairs() {
    let mut m = board(77, 0, 16, 16);
    m.cpu_write(0x9fff, 0x52);
    assert_eq!((m.cpu_peek(0x8000), m.ppu_peek(0)), (8, 10));
    for i in 2..8 {
        m.ppu_write(i * 1024, i as u8);
    }
    m.cpu_write(0x9fff, 0x71);
    assert_eq!(chr(&mut *m), [14, 15, 2, 3, 4, 5, 6, 7]);
    let mut i = info(156, 0, 16, 64);
    i.chr_rom[300 * 1024] = 0xab;
    let mut m = create(&i).unwrap();
    m.cpu_write(0xc009, 44);
    m.cpu_write(0xc00d, 1);
    m.cpu_write(0xc010, 6);
    assert_eq!((m.cpu_peek(0x8000), m.ppu_read(0x1400)), (12, 0xab));
}

#[test]
fn sachen_command_decoders_and_tcu01_output_latch() {
    for (id, pattern) in [(150, 48), (243, 88)] {
        let mut m = board(id, 0, 16, 16);
        for (reg, v) in [(2, 1), (4, 1), (5, 3), (6, 2), (7, 2)] {
            m.cpu_write(0x4100, reg);
            m.cpu_write(0x4101, v);
        }
        assert_eq!(
            (m.cpu_peek(0x8000), m.ppu_peek(0), m.base().mirroring),
            (12, pattern, Mirroring::Horizontal)
        );
    }
    let mut m = board(147, 0, 16, 16);
    m.cpu_write(0x4101, 0);
    m.cpu_write(0x4102, 0x2bu8.rotate_left(2));
    m.cpu_write(0x4100, 0);
    assert_eq!(m.cpu_read(0x4100, 0), 0x2bu8.rotate_left(2));
    assert_eq!(m.cpu_peek(0x8000), 0);
    m.cpu_write(0x8000, 0);
    assert_eq!((m.cpu_peek(0x8000), m.ppu_peek(0)), (12, 40));
}

#[test]
fn multicart_address_and_data_latches() {
    for (id, addr, data, lo, hi, chr_bank) in [
        (15, 0x8001, 5, 10, 14, 0),
        (41, 0x6015, 0, 20, 22, 64),
        (57, 0x8800, 0x65, 6, 6, 32),
        (58, 0x8053, 0, 6, 6, 16),
        (61, 0x8332, 0, 10, 10, 24),
        (62, 0x8522, 1, 10, 10, 72),
        (200, 0x8003, 0, 6, 6, 24),
        (201, 0x8003, 0, 12, 14, 24),
        (202, 0x8006, 0, 6, 6, 24),
        (203, 0x9fff, 0x16, 10, 10, 16),
        (212, 0xc005, 0, 8, 10, 40),
        (213, 0x8053, 0, 6, 6, 16),
        (225, 0x9143, 0, 10, 10, 24),
        (226, 0x8000, 0x25, 10, 10, 0),
        (227, 0x8294, 0, 10, 10, 0),
        (228, 0x8162, 1, 10, 10, 72),
        (229, 0x8005, 0, 10, 10, 40),
        (231, 0x8026, 0, 12, 14, 0),
        (232, 0x8000, 0x08, 8, 14, 0),
        (233, 0x8000, 0x25, 10, 10, 0),
        (235, 0x8805, 0, 20, 20, 0),
        (241, 0x8000, 3, 12, 14, 0),
        (242, 0x8294, 0, 10, 10, 0),
    ] {
        let mut m = board(id, 0, 32, 16);
        m.cpu_write(addr, data);
        assert_eq!(
            [m.cpu_peek(0x8000), m.cpu_peek(0xc000), m.ppu_peek(0)],
            [lo, hi, chr_bank],
            "mapper {id}"
        );
    }
}

#[test]
fn multicart_inner_registers_open_sockets_and_scratch_ram() {
    let mut m = board(41, 0, 16, 16);
    m.cpu_write(0x9fff, 3);
    assert_eq!(m.ppu_peek(0), 0);
    m.cpu_write(0x6004, 0);
    m.cpu_write(0x9fff, 2);
    assert_eq!(m.ppu_peek(0), 16);
    let mut m = board(225, 0, 32, 4);
    m.cpu_write(0x5806, 0xed);
    assert_eq!(m.cpu_read(0x5ffe, 0xb0), 0xbd);
    let mut m = board(228, 0, 96, 4);
    m.cpu_write(0x9000, 0);
    assert_eq!(m.cpu_read(0x8000, 0x75), 0x75);
    m.cpu_write(0x9800, 0);
    assert_eq!(m.cpu_peek(0x8000), 128);
    let mut m = board(232, 1, 16, 0);
    m.cpu_write(0x8000, 8);
    m.cpu_write(0xc000, 2);
    assert_eq!(prg(&mut *m), [20, 21, 22, 23]);
}

#[test]
fn cne_independent_rom_windows_ram_and_vector_override() {
    let mut m = board(246, 0, 32, 8);
    for i in 0..4 {
        m.cpu_write(0x6000 + i, 5 + i as u8);
        m.cpu_write(0x6004 + i, 8 + i as u8);
    }
    assert_eq!(prg(&mut *m), [5, 6, 7, 8]);
    assert_eq!(chr(&mut *m), [16, 17, 18, 19, 20, 21, 22, 23]);
    assert_eq!(m.cpu_peek(0xfffc), 24);
    assert_eq!(m.cpu_peek(0xffe0), 8);
    m.cpu_write(0x6800, 0xab);
    assert_eq!(m.cpu_read(0x6800, 0), 0xab);
    assert_eq!(m.cpu_read(0x7000, 0x96), 0x96);
}
#[test]
fn supported_registry_is_sorted_and_constructs_every_listed_board() {
    let mut i = info(0, 0, 8, 8);
    assert!(super::super::SUPPORTED
        .windows(2)
        .all(|pair| pair[0] < pair[1]));
    for &id in super::super::SUPPORTED {
        i.mapper = id;
        let m = create(&i).unwrap();
        assert_eq!(m.base().mapper_id, id);
    }
}

/// The iNES 1.0 image of `info`'s board: 128 KiB of PRG and CHR ROM, horizontal mirroring.
fn ines1(mapper: u16) -> RomInfo {
    let mut info = info(mapper, 0, 8, 16);
    info.nes2 = false;
    info
}

fn pages(m: &dyn Mapper) -> [u8; 4] {
    m.base().nt_map.map(|page| match page {
        crate::NtSource::Ciram(page) => page,
        crate::NtSource::Chr(_) => unreachable!(),
    })
}

/// Boards numbered 152 and 207 since NES 2.0 come with iNES 1.0 headers for 70 and 80.
/// The bit with which their games pick the nametable page has no other use there.
#[test]
fn old_headers_do_not_hide_the_boards_that_pick_the_nametable_page() {
    // (mapper, register, plain bank, the same bank with the page bit, pages of a hardwired board)
    for (id, a, plain, paged) in [(70, 0x9fff, 0x35, 0xb5), (80, 0x7ef0, 0x0a, 0x8a)] {
        let mut m = create(&ines1(id)).unwrap();
        // Never seen the bit: solder pads.
        m.cpu_write(a, plain);
        assert_eq!(pages(&*m), [0, 0, 1, 1], "mapper {id}");
        let hardwired = m.save_state();
        let banks = (prg(&mut *m), chr(&mut *m));
        m.cpu_write(a, paged);
        let upper = if id == 70 { [1; 4] } else { [1, 1, 0, 0] };
        assert_eq!(pages(&*m), upper, "mapper {id}");
        assert_eq!((prg(&mut *m), chr(&mut *m)), banks, "the bit is not part of the bank");
        let on_upper = m.save_state();
        m.cpu_write(a, plain);
        assert_eq!(pages(&*m), [0; 4], "mapper {id}");
        let on_lower = m.save_state();

        // A fresh console loads all three: also saves made before the board was known.
        for (state, now) in [(&hardwired, [0, 0, 1, 1]), (&on_upper, upper), (&on_lower, [0; 4])] {
            let mut m = create(&ines1(id)).unwrap();
            m.load_state(state).unwrap();
            assert_eq!(pages(&*m), now);
            assert!(m.save_state() == *state);
            let one_screen = now != [0, 0, 1, 1];
            m.cpu_write(a, plain);
            assert_eq!(pages(&*m), if one_screen { [0; 4] } else { now }, "mapper {id}");
            m.cpu_write(a, paged);
            assert_eq!(pages(&*m), upper);
        }

        // Where the bit is masked by a bus conflict, or the header is a NES 2.0 one, nothing changes.
        let mut nes2 = board(id, 0, 8, 16);
        nes2.cpu_write(a, paged);
        assert_eq!(pages(&*nes2), [0, 0, 1, 1]);
    }
    let mut m = create(&ines1(70)).unwrap();
    m.cpu_write(0x8000, 0xff); // the ROM drives 0
    assert_eq!(pages(&*m), [0, 0, 1, 1]);
    // The X1-005's own mirroring register keeps working, but not on the 207 wiring.
    let mut m = create(&ines1(80)).unwrap();
    m.cpu_write(0x7ef6, 1);
    assert_eq!(pages(&*m), [0, 1, 0, 1]);
    m.cpu_write(0x7ef1, 0x80);
    m.cpu_write(0x7ef6, 0);
    assert_eq!(pages(&*m), [0, 0, 1, 1]);
    // With 256 KiB of CHR ROM the bit is part of the bank.
    let mut big = info(80, 0, 8, 32);
    big.nes2 = false;
    let mut m = create(&big).unwrap();
    m.cpu_write(0x7ef0, 0x8a);
    assert_eq!((pages(&*m), m.ppu_peek(0)), ([0, 0, 1, 1], 0x8a));
}

/// Up to 128 KiB, bit 7 of an iNES 1.0 image for mapper 70 can only be the nametable page of
/// mapper 152. An enlarged image uses it for its banks.
#[test]
fn an_enlarged_mapper_70_image_keeps_its_mirroring() {
    for (prg, stays) in [(8, false), (16, true)] {
        let mut bytes = image(70, 0, prg, 16);
        bytes[7] &= 0xf0;
        bytes[8..16].fill(0);
        let mut m = create(&parse(&bytes).unwrap()).unwrap();
        let before = m.base().mirroring;
        m.cpu_write(0xffff, 0x90); // the ROM has $FF there, so no bus conflict
        assert_eq!(m.base().mirroring == before, stays, "{prg} banks");
        assert_eq!(m.cpu_read(0x8000, 0), if stays { 18 } else { 2 });
    }
}
