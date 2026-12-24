use super::*;

fn clocks(m: &mut dyn Mapper, n: usize) {
    for _ in 0..n {
        m.cpu_clock();
    }
}

#[test]
fn vrc_wiring_nibbles_and_irq_modes() {
    for (id, sub, a, b) in [
        (21, 1, 2, 4),
        (21, 2, 64, 128),
        (23, 1, 1, 2),
        (23, 2, 4, 8),
        (25, 1, 2, 1),
        (25, 2, 8, 4),
        (21, 0, 64, 128),
        (23, 0, 1, 2),
        (25, 0, 8, 4),
    ] {
        let mut m = board(id, sub, 8, 16);
        m.cpu_write(0xb000 | b, 5);
        m.cpu_write(0xb000 | b | a, 3);
        assert_eq!(m.ppu_read(0x400), 0x35);
        m.cpu_write(0x8000, 5);
        m.cpu_write(0x9000 | b, 2);
        assert_eq!(prg(&mut *m), [14, 1, 5, 15]);
        m.cpu_write(0xf000, 14);
        m.cpu_write(0xf000 | a, 15);
        for (mode, cycles) in [(6, 2), (2, 228)] {
            m.cpu_write(0xf000 | b, mode);
            clocks(&mut *m, cycles - 1);
            assert!(!m.irq());
            m.cpu_clock();
            assert!(m.irq());
            m.cpu_write(0xf000 | a | b, 0);
            assert!(!m.irq());
        }
    }
}

/// <https://www.nesdev.org/wiki/VRC_IRQ>: acknowledging copies the bit "enable
/// after acknowledgement" (A) into the enable bit (E), and leaves the counter alone.
#[test]
fn vrc_irq_acknowledge_copies_the_enable_bit() {
    // Mapper, submapper, writes that set the latch to $F0, control, acknowledge.
    type Writes = &'static [(u16, u8)];
    let boards: [(u16, u8, Writes, u16, u16); 4] = [
        (23, 1, &[(0xf000, 0), (0xf001, 15)], 0xf002, 0xf003),
        (24, 0, &[(0xf000, 0xf0)], 0xf001, 0xf002),
        (26, 0, &[(0xf000, 0xf0)], 0xf002, 0xf001),
        (85, 2, &[(0xe010, 0xf0)], 0xf000, 0xf010),
    ];
    // From $F0 it takes 16 clocks, and in cycle mode (4) every CPU cycle is one.
    const CLOCKS: usize = 16;
    for (mapper, submapper, latch, control, acknowledge) in boards {
        for after_acknowledge in [0, 1] {
            let mut m = board(mapper, submapper, 8, 4);
            latch.iter().for_each(|&(addr, value)| m.cpu_write(addr, value));
            let interrupts_in = |m: &mut dyn Mapper, cycles| {
                clocks(m, cycles - 1);
                let early = m.irq();
                m.cpu_clock();
                (early, m.irq())
            };
            // Enabled now, and again after the acknowledgement only with A set.
            m.cpu_write(control, 4 | 2 | after_acknowledge);
            assert_eq!(interrupts_in(&mut *m, CLOCKS), (false, true), "mapper {mapper}");
            for _ in 0..3 {
                m.cpu_write(acknowledge, 0);
                assert!(!m.irq());
                let again = (false, after_acknowledge != 0);
                assert_eq!(interrupts_in(&mut *m, CLOCKS), again, "mapper {mapper}, A={after_acknowledge}");
            }
            // Loaded but not enabled, it only starts with the acknowledgement.
            m.cpu_write(control, 4 | 2);
            m.cpu_write(control, 4 | after_acknowledge);
            clocks(&mut *m, 1000);
            assert!(!m.irq(), "mapper {mapper} counts while it is off");
            m.cpu_write(acknowledge, 0);
            let starts = (false, after_acknowledge != 0);
            assert_eq!(interrupts_in(&mut *m, CLOCKS), starts, "mapper {mapper}, A={after_acknowledge}");
        }
    }
}

#[test]
fn vrc2_microwire_chr_shift_and_hardwired_prg_mode() {
    for (id, sub, high) in [(22, 0, 2), (23, 3, 1), (25, 3, 2)] {
        let mut m = board(id, sub, 8, 8);
        m.cpu_write(0x6004, 1);
        assert_eq!(m.cpu_read(0x6fff, 0xfe), 0xff);
        assert_eq!(m.cpu_read(0x7000, 0xae), 0xae);
        m.cpu_write(0xb000, 2);
        m.cpu_write(0xb000 | high, 1);
        assert_eq!(m.ppu_read(0), if id == 22 { 9 } else { 18 });
        m.cpu_write(0x9003, 3);
        assert_eq!(m.base().mirroring, Mirroring::Horizontal);
        assert_eq!(m.cpu_peek(0xc000), 14);
    }
}

#[test]
fn vrc6_pin_swap_nametables_and_three_dacs() {
    for (id, one, two) in [(24, 1, 2), (26, 2, 1)] {
        let mut m = board(id, 0, 8, 8);
        m.cpu_write(0x8000, 3);
        m.cpu_write(0xc000, 11);
        assert_eq!(prg(&mut *m), [6, 7, 11, 15]);
        m.cpu_write(0xd000 | one, 19);
        assert_eq!(m.ppu_peek(0x400), 19);
        m.cpu_write(0xe000 | two, 20);
        m.cpu_write(0xb003, 0x30);
        assert_eq!(m.ppu_read(0x2400), 21);
        for base in [0x9000, 0xa000, 0xb000] {
            m.cpu_write(base, 0x9f);
            m.cpu_write(base | two, 128);
            clocks(&mut *m, 4);
            assert!(m.audio_output() > 0.0);
            m.cpu_write(base | two, 0);
            assert_eq!(m.audio_output(), 0.0);
        }
        m.cpu_write(0xf000, 255);
        m.cpu_write(0xf000 | one, 6);
        m.cpu_clock();
        assert!(m.irq());
        m.cpu_write(0xf000 | two, 0);
        assert!(!m.irq());
    }
}

#[test]
fn fme_banks_ram_rom_irq_and_psg() {
    let mut i = info(69, 0, 8, 4);
    i.prg_ram_size = 0x4000;
    let mut m = create(&i).unwrap();
    for (reg, val) in [(3, 12), (9, 5), (8, 3)] {
        m.cpu_write(0x8000, reg);
        m.cpu_write(0xa000, val);
    }
    assert_eq!(
        (m.ppu_peek(0xc00), m.cpu_peek(0x8000), m.cpu_peek(0x6000)),
        (12, 5, 3)
    );
    for (bank, val) in [(0xc0, 45), (0xc1, 64)] {
        m.cpu_write(0xa000, bank);
        m.cpu_write(0x6000, val);
    }
    m.cpu_write(0xa000, 0xc0);
    assert_eq!(m.cpu_peek(0x6000), 45);
    m.cpu_write(0xa000, 0x40);
    assert_eq!(m.cpu_read(0x6000, 0xea), 0xea);
    for (reg, val) in [(14, 1), (15, 0), (13, 129)] {
        m.cpu_write(0x8000, reg);
        m.cpu_write(0xa000, val);
    }
    m.cpu_clock();
    assert!(!m.irq());
    m.cpu_clock();
    assert!(m.irq());
    for i in 0..3 {
        for (reg, val) in [(7, 0x38), (8 + i, 15)] {
            m.cpu_write(0xc000, reg);
            m.cpu_write(0xe000, val);
        }
        let samples: Vec<_> = (0..32)
            .map(|_| {
                m.cpu_clock();
                m.audio_output()
            })
            .collect();
        assert!(samples.contains(&0.0) && samples.iter().any(|&s| s > 0.2));
        m.cpu_write(0xe000, 0);
        assert_eq!(m.audio_output(), 0.0);
    }
}

#[test]
fn namco163_internal_ports_ciram_irq_and_wave_phase() {
    let mut m = board(19, 3, 8, 4);
    m.cpu_write(0xe000, 9);
    assert_eq!(m.cpu_peek(0x8000), 9);
    m.cpu_write(0xc000, 20);
    assert_eq!(m.ppu_peek(0x2000), 20);
    m.cpu_write(0x8000, 0xe1);
    m.cpu_write(0xc800, 0xe1);
    m.ppu_write(0x10, 0x42);
    assert_eq!(m.ppu_peek(0x2410), 0x42);
    m.cpu_write(0x5000, 0xfd);
    m.cpu_write(0x5800, 0xff);
    m.cpu_clock();
    assert!(!m.irq());
    m.cpu_clock();
    assert!(m.irq());
    assert_eq!(m.cpu_read(0x5000, 0), 255);
    assert!(m.irq());
    m.cpu_write(0x5000, 0);
    assert!(!m.irq());
    m.cpu_write(0xf800, 0x80);
    m.cpu_write(0x4800, 0xff);
    m.cpu_write(0xf800, 0xf8);
    for v in [1, 0, 0, 0, 0, 0, 0, 15] {
        m.cpu_write(0x4800, v);
    }
    assert_eq!(m.cpu_read(0x4800, 0), 15);
    clocks(&mut *m, 15);
    assert!(m.audio_output() > 0.0);
    m.cpu_write(0xf800, 0x79);
    assert_eq!(m.cpu_peek(0x4800), 1);
    m.cpu_write(0xe000, 64);
    assert_eq!(m.audio_output(), 0.0);
}

#[test]
fn namco210_175_and_340_board_wiring() {
    for sub in [1, 2] {
        let mut i = info(210, sub, 8, 4);
        i.prg_ram_size = 2048;
        let mut m = create(&i).unwrap();
        m.cpu_write(0xe000, 0x45);
        m.cpu_write(0x8000, 9);
        assert_eq!((m.cpu_peek(0x8000), m.ppu_peek(0)), (5, 9));
        m.cpu_write(0xc000, 1);
        m.cpu_write(0x6000, 99);
        assert_eq!(m.cpu_read(0x6800, 0), if sub == 1 { 99 } else { 0 });
        assert_eq!(
            m.base().mirroring,
            if sub == 1 {
                Mirroring::Horizontal
            } else {
                Mirroring::Vertical
            }
        );
    }
}

#[test]
fn family_circuit_91_mapper_19_header_becomes_namco175_with_2k_battery_wram() {
    let mut bytes = image(19, 0, 32, 16);
    bytes[6] |= 3; // battery, vertical mirroring
    bytes[7] &= 0xf0; // iNES 1.0
    bytes[8..16].fill(0);
    let mut i = parse(&bytes).unwrap();
    i.crc32 = 0xC247_CC80;
    let crc32 = i.crc32;
    crate::db::apply(&mut i, crc32);
    let mut m = create(&i).unwrap();
    assert_eq!(m.name(), "Namco 175");
    m.ppu_write(0x2000, 0x5a);
    m.cpu_write(0xc000, 1); // WRAM enable, not a Namco 163 nametable select
    assert_eq!(m.ppu_read(0x2000), 0x5a);
    m.cpu_write(0x6000, 0x42);
    assert_eq!(m.cpu_peek(0x7800), 0x42);
    assert_eq!(m.battery_ram().map(<[u8]>::len), Some(2048));
    m.cpu_write(0xc000, 0);
    assert_eq!(m.cpu_read(0x6000, 0xee), 0xee);
}
/// Pressing reset must bring back the bank with the reset vector.
#[test]
fn mmc5_detects_the_reset_button() {
    let mut m = board(5, 0, 16, 8);
    let vector_bank = m.cpu_read(0xfffc, 0);
    assert_eq!(vector_bank, 31);
    for (register, value) in
        [(0x5100, 1), (0x5117, 0x80), (0x5102, 2), (0x5103, 1), (0x5104, 0), (0x5130, 3), (0x5114, 0x83), (0x5105, 0x44)]
    {
        m.cpu_write(register, value);
    }
    assert_ne!(m.cpu_read(0xfffc, 0), vector_bank);
    m.reset(true);
    assert_eq!(m.cpu_read(0xfffc, 0), vector_bank);
    // RAM is write-protected and ExRAM read-only; $5114 and $5105 stay.
    m.cpu_write(0x6000, 0x5a);
    m.cpu_write(0x5c00, 0x5a);
    assert_eq!((m.cpu_read(0x6000, 0), m.cpu_read(0x5c00, 0)), (0, 0));
    assert_eq!(m.cpu_read(0x8000, 0), 3);
    m.ppu_write(0x2000, 0x21);
    m.ppu_write(0x2400, 0x42);
    assert_eq!((m.ppu_read(0x2800), m.ppu_read(0x2c00)), (0x21, 0x42));
}

#[test]
fn mmc5_rom_ram_modes_and_multiplier() {
    let mut i = info(5, 0, 16, 8);
    i.prg_ram_size = 65536;
    let mut m = create(&i).unwrap();
    for (addr, v) in [
        (0x5114, 0x85),
        (0x5115, 0x87),
        (0x5116, 0x8d),
        (0x5117, 0x9b),
    ] {
        m.cpu_write(addr, v);
    }
    for (mode, want) in [
        (0, [24, 25, 26, 27]),
        (1, [6, 7, 26, 27]),
        (2, [6, 7, 13, 27]),
        (3, [5, 7, 13, 27]),
    ] {
        m.cpu_write(0x5100, mode);
        assert_eq!(prg(&mut *m), want);
    }
    m.cpu_write(0x5114, 3);
    m.cpu_write(0x5113, 3);
    m.cpu_write(0x8001, 99);
    assert_eq!(m.cpu_peek(0x6001), 0);
    m.cpu_write(0x5102, 2);
    m.cpu_write(0x5103, 1);
    m.cpu_write(0x8001, 99);
    assert_eq!(m.cpu_peek(0x6001), 99);
    m.cpu_write(0x5205, 253);
    m.cpu_write(0x5206, 17);
    assert_eq!(
        u16::from_le_bytes([m.cpu_peek(0x5205), m.cpu_peek(0x5206)]),
        253 * 17
    );
}

#[test]
fn mmc5_ppu_fetch_sequence_irq_and_exram() {
    let mut m = board(5, 0, 8, 16);
    m.cpu_write(0x5105, 0xff);
    m.cpu_write(0x5106, 0x98);
    m.cpu_write(0x5107, 2);
    assert_eq!((m.ppu_read(0x2001), m.ppu_read(0x23c0)), (0x98, 0xaa));
    m.cpu_write(0x5104, 2);
    m.cpu_write(0x5c00, 0xc6);
    m.cpu_write(0x5104, 3);
    m.cpu_write(0x5c00, 0);
    assert_eq!(m.cpu_peek(0x5c00), 0xc6);
    m.cpu_write(0x5105, 0xaa);
    assert_eq!(m.ppu_peek(0x2000), 0);
    m.cpu_write(0x5104, 0);
    assert_eq!(m.ppu_peek(0x2000), 0xc6);
    m.cpu_write(0x5104, 1);
    m.snoop_cpu_write(0x2000, 32);
    m.snoop_cpu_write(0x2001, 24);
    m.cpu_write(0x5120, 13);
    m.cpu_write(0x5128, 9);
    m.cpu_write(0x5203, 1);
    for _ in 0..3 {
        m.ppu_bus_address(0x2000);
    }
    assert_eq!(m.cpu_peek(0x5204), 64);
    m.ppu_bus_address(0x23c0);
    assert_eq!(m.ppu_read(0x23c0), 255);
    m.ppu_bus_address(0);
    assert_eq!(m.ppu_read(0), 24);
    m.cpu_write(0x5104, 0);
    assert_eq!(m.ppu_read(0), 9);
    for _ in 3..=130 {
        m.ppu_bus_address(0);
    }
    assert_eq!(m.ppu_read(0), 13);
    for _ in 0..3 {
        m.ppu_bus_address(0x2000);
    }
    assert_eq!(m.cpu_peek(0x5204), 192);
    assert!(!m.irq());
    m.cpu_write(0x5204, 128);
    assert!(m.irq());
    m.cpu_read(0x5204, 0);
    assert!(!m.irq());
    clocks(&mut *m, 3);
    assert_eq!(m.cpu_peek(0x5204), 0);
}

#[test]
fn mmc5_pulse_and_pcm_read_irq() {
    let mut m = board(5, 0, 4, 1);
    for ch in 0..2 {
        m.cpu_write(0x5015, 1 << ch);
        m.cpu_write(0x5000 + 4 * ch, 0x9f);
        m.cpu_write(0x5003 + 4 * ch, 8);
        assert!((0..16).any(|_| {
            m.cpu_clock();
            m.audio_output() != 0.
        }));
        m.cpu_write(0x5015, 0);
        assert_eq!(m.audio_output(), 0.);
    }
    m.cpu_write(0x5011, 40);
    let dc = m.audio_output();
    assert_ne!(dc, 0.);
    m.cpu_write(0x5114, 128);
    m.cpu_write(0x5010, 129);
    m.cpu_peek(0x8000);
    assert!(!m.irq());
    m.cpu_read(0x8000, 0);
    assert!(m.irq());
    assert_eq!(m.audio_output(), dc);
    assert_ne!(m.cpu_read(0x5010, 0) & 128, 0);
    assert!(!m.irq());
}

#[test]
fn vrc7_submappers_irq_and_opll_key_on() {
    for (sub, port) in [(1, 8), (2, 16), (0, 16)] {
        let mut m = board(85, sub, 8, 4);
        m.cpu_write(0x8000 | port, 7);
        m.cpu_write(0xa000 | port, 19);
        assert_eq!((m.cpu_peek(0xa000), m.ppu_peek(0x400)), (7, 19));
        m.cpu_write(0xe000 | port, 255);
        m.cpu_write(0xf000, 6);
        m.cpu_clock();
        assert!(m.irq());
        m.cpu_write(0xf000 | port, 0);
        assert!(!m.irq());
        for (reg, val) in [(0x30, 0x30), (0x10, 0xa1), (0x20, 0x17)] {
            m.cpu_write(0x9000 | port, reg);
            m.cpu_write(0x9020 | port, val);
        }
        let active = (0..8000).any(|_| {
            m.cpu_clock();
            m.audio_output().abs() > 0.0001
        });
        assert_eq!(active, sub != 1);
        m.cpu_write(0xe000, 64);
        assert_eq!(m.audio_output(), 0.);
    }
}

#[test]
fn datach_battery_includes_both_chips_and_accepts_old_saves() {
    let mut i = info(157, 0, 2, 0);
    i.battery = true;
    i.prg_nvram_size = 128;
    let mut m = create(&i).unwrap();
    assert_eq!(m.load_battery_ram(&[0x42; 128]), crate::BatteryFit::Partial);
    m.base_mut().prg_ram[383] = 0x71;
    let saved = m.battery_ram().unwrap();
    assert_eq!(saved.len(), 384);
    assert_eq!((saved[127], saved[128], saved[383]), (0x42, 0xff, 0x71));
}

#[test]
fn ines_mmc5_saves_all_banks_and_imports_the_first_bank() {
    let mut bytes = image(5, 0, 2, 1);
    bytes[6] |= 2;
    bytes[7] = 0;
    let mut m = create(&parse(&bytes).unwrap()).unwrap();
    assert_eq!(m.load_battery_ram(&[0x42; 8192]), crate::BatteryFit::Partial);
    assert_eq!(m.cpu_peek(0x6000), 0x42);
    m.cpu_write(0x5102, 2);
    m.cpu_write(0x5103, 1);
    m.cpu_write(0x5113, 7);
    m.cpu_write(0x7fff, 0x71);
    let save = m.battery_ram().unwrap();
    assert_eq!(save.len(), 65536);
    assert_eq!(save[65535], 0x71);
}

/// $9002 only reaches the RAM on boards that use the VRC4's enable output,
/// the ones with 2 KiB.
#[test]
fn vrc4_ram_of_8k_is_always_there() {
    for (size, always) in [(5, false), (7, true)] {
        let mut bytes = image(25, 1, 8, 8);
        bytes[10] = size;
        let mut m = create(&parse(&bytes).unwrap()).unwrap();
        m.cpu_write(0x9001, 1); // A1 selects port 1, A0 port 2
        m.cpu_write(0x6000, 0x5a);
        assert_eq!(m.cpu_read(0x6000, 0xee), 0x5a);
        m.cpu_write(0x9001, 0);
        assert_eq!(m.cpu_read(0x6000, 0xee), if always { 0x5a } else { 0xee });
        m.reset(false);
        m.cpu_write(0x6000, 0x11);
        assert_eq!(m.cpu_read(0x6000, 0xee), if always { 0x11 } else { 0xee });
    }
}

#[test]
fn vrc_restores_open_and_resolved_wiring() {
    let mut m = board(23, 0, 2, 8);
    let open = m.save_state();
    m.cpu_write(0xb008, 3);
    m.load_state(&open).unwrap();
    m.cpu_write(0xb002, 5); // Resolve to A0/A1.
    m.cpu_write(0xb008, 6);
    assert_eq!(&chr(&mut *m)[..2], &[6, 5]);
    let resolved = m.save_state();
    let mut fresh = board(23, 0, 2, 8);
    fresh.load_state(&resolved).unwrap();
    fresh.cpu_write(0xb008, 7);
    assert_eq!(&chr(&mut *fresh)[..2], &[7, 5]);
}

#[test]
fn mapper_16_can_still_detect_the_first_device_byte_after_load() {
    let mut i = info(16, 0, 2, 1);
    i.nes2 = false;
    let mut m = create(&i).unwrap();
    start(&mut *m);
    let undecided = m.save_state();
    send_byte(&mut *m, 0xa0);
    m.load_state(&undecided).unwrap();
    send_byte(&mut *m, 0x36 << 1);
    send_byte(&mut *m, 0x79);
    stop(&mut *m);
    assert_eq!(m.base().prg_ram[0x36], 0x79);
    let small = m.save_state();
    m.load_state(&small).unwrap();
    start(&mut *m);
    send_byte(&mut *m, 0xa0);
    send_byte(&mut *m, 0x35);
    stop(&mut *m);
    assert_eq!(m.base().prg_ram[0x50], 0x35);
}

#[test]
fn active_expansion_chips_replay_their_audio_and_irq_lines() {
    for (mapper, sub) in [(24, 0), (85, 2), (19, 3), (5, 0)] {
        let mut cart = board(mapper, sub, 8, 4);
        let writes: &[(u16, u8)] = match mapper {
            24 => &[
                (0x9000, 0x3f),
                (0x9001, 12),
                (0x9002, 128),
                (0xf000, 0xf0),
                (0xf001, 2),
            ],
            85 => &[
                (0x9010, 0x30),
                (0x9030, 0x30),
                (0x9010, 0x10),
                (0x9030, 0xa1),
                (0x9010, 0x20),
                (0x9030, 0x17),
                (0xe010, 0xf0),
                (0xf000, 2),
            ],
            19 => &[
                (0xf800, 0),
                (0x4800, 0xef),
                (0xf800, 0x78),
                (0x4800, 5),
                (0xf800, 0x7f),
                (0x4800, 15),
                (0x5000, 0),
                (0x5800, 0xf0),
            ],
            5 => &[
                (0x5104, 2),
                (0x5c12, 0x57),
                (0x5015, 1),
                (0x5000, 0x9f),
                (0x5002, 12),
                (0x5003, 8),
            ],
            _ => unreachable!(),
        };
        for &(addr, value) in writes {
            cart.cpu_write(addr, value);
        }
        clocks(&mut *cart, 493);
        let saved = cart.save_state();
        let probe = |m: &mut dyn Mapper| -> Vec<_> {
            (0..8192)
                .map(|_| {
                    m.cpu_clock();
                    (m.audio_output().to_bits(), m.irq())
                })
                .collect()
        };
        let expected = probe(&mut *cart);
        assert!(
            expected.iter().any(|&(s, _)| s != 0),
            "mapper {mapper} was silent"
        );
        for &(addr, value) in writes {
            cart.cpu_write(addr, !value);
        }
        assert_ne!(cart.save_state(), saved);
        cart.load_state(&saved).unwrap();
        assert_eq!(cart.save_state(), saved);
        assert_eq!(probe(&mut *cart), expected, "mapper {mapper}");
    }
}

fn bus(m: &mut dyn Mapper, scl: bool, sda: bool) {
    m.cpu_write(0x800d, (u8::from(scl) << 5) | (u8::from(sda) << 6));
}
fn start(m: &mut dyn Mapper) {
    bus(m, false, true);
    bus(m, true, true);
    bus(m, true, false);
    bus(m, false, false);
}
fn stop(m: &mut dyn Mapper) {
    bus(m, false, false);
    bus(m, true, false);
    bus(m, true, true);
}
fn send_byte(m: &mut dyn Mapper, byte: u8) {
    for bit in (0..8).rev() {
        let b = byte & (1 << bit) != 0;
        bus(m, false, b);
        bus(m, true, b);
        bus(m, false, b);
    }
    bus(m, false, true);
    bus(m, true, true);
    assert_eq!(m.cpu_read(0x6000, 0xff) & 16, 0);
    bus(m, false, true);
}
fn receive_byte(m: &mut dyn Mapper) -> u8 {
    let mut byte = 0;
    for _ in 0..8 {
        bus(m, true, true);
        byte = (byte << 1) | ((m.cpu_read(0x6000, 0) >> 4) & 1);
        bus(m, false, true);
    }
    bus(m, true, true);
    bus(m, false, true);
    byte
}
#[test]
fn bandai_serial_save_round_trip() {
    for (id, sub, small) in [(16, 5, false), (159, 0, true), (157, 0, false)] {
        let mut i = info(id, sub, 8, 4);
        i.battery = true;
        i.prg_nvram_size = if small { 128 } else { 256 };
        let mut m = create(&i).unwrap();
        let m = &mut *m;
        start(m);
        if !small {
            send_byte(m, 0xa0);
        }
        send_byte(m, if small { 0x36 * 2 } else { 0x36 });
        send_byte(m, 0xb5);
        // The first byte is still in the chip's page buffer until STOP.
        let mid_transaction = m.save_state();
        send_byte(m, 0x00);
        stop(m);
        assert_eq!(m.battery_ram().unwrap()[0x37], 0x00);
        m.load_state(&mid_transaction).unwrap();
        assert_eq!(m.save_state(), mid_transaction);
        send_byte(m, 0x49);
        stop(m);
        let save = m.battery_ram().unwrap().to_vec();
        assert_eq!(&save[0x36..0x38], &[0xb5, 0x49]);
        let mut restored = create(&i).unwrap();
        assert_eq!(restored.load_battery_ram(&save), crate::BatteryFit::Exact);
        let m = &mut *restored;
        start(m);
        if !small {
            send_byte(m, 0xa0);
            send_byte(m, 0x36);
            start(m);
        }
        send_byte(m, if small { 0x6d } else { 0xa1 });
        assert_eq!(receive_byte(m), 0xb5);
        stop(m);
        m.cpu_write(0x8008, 3);
        assert_eq!(m.cpu_peek(0x8000), 6);
    }
}
#[test]
fn bandai_irq_register_decode_and_outer_prg_ram() {
    for (sub, reg) in [(4, 0x6000), (5, 0x8000)] {
        let mut m = board(16, sub, 8, 4);
        m.cpu_write(reg + 2, 4);
        assert_eq!(m.ppu_peek(0x800), 4);
        m.cpu_write(reg + 8, 3);
        m.cpu_write((reg ^ 0xe000) + 8, 0);
        assert_eq!(m.cpu_peek(0x8000), 6);
        m.cpu_write(reg + 11, 1);
        m.cpu_write(reg + 10, 1);
        m.cpu_clock();
        assert!(!m.irq());
        m.cpu_clock();
        assert!(m.irq());
        m.cpu_write(reg + 10, 0);
        assert!(!m.irq());
    }
    let mut m = board(153, 0, 32, 0);
    m.cpu_write(0x8001, 1);
    m.ppu_bus_address(0x400);
    assert_eq!(prg(&mut *m), [32, 33, 62, 63]);
    m.cpu_write(0x800d, 32);
    // Famicom Jump II hangs if its SRAM powers up as all zeros.
    assert_eq!(m.cpu_peek(0x6bbc), 0xff);
    m.cpu_write(0x6000, 45);
    assert_eq!(m.cpu_peek(0x6000), 45);
}
#[test]
fn namco_battery_only_internal_ram_and_averaged_channels() {
    let mut bytes = image(19, 3, 8, 4);
    bytes[6] |= 2;
    let (_, mut m) = crate::load(&bytes).unwrap();
    assert_eq!(m.battery_ram().unwrap().len(), 128);
    m.cpu_write(0xf800, 0x40);
    m.cpu_write(0x6000, 0xdc);
    assert_eq!(m.cpu_read(0x6000, 0x2a), 0x2a);
    // Channel 8 reads nibble F, channel 7 reads nibble 1. They cancel
    // at equal volumes after the second 15-cycle service interval.
    for (reg, v) in [(0, 0x1f), (0x7f, 0x1f), (0x76, 1), (0x77, 15)] {
        m.cpu_write(0xf800, reg);
        m.cpu_write(0x4800, v);
    }
    clocks(&mut *m, 14);
    assert_eq!(m.audio_output(), 0.0);
    m.cpu_clock();
    assert!(m.audio_output() > 0.0);
    clocks(&mut *m, 15);
    assert_eq!(m.audio_output(), 0.0);
    m.cpu_write(0xf800, 0xff);
    m.cpu_write(0x4800, 0xab);
    m.cpu_write(0x4800, 0xcd);
    assert_eq!(m.battery_ram().unwrap()[127], 0xcd);
    assert_eq!(m.battery_ram().unwrap()[0], 0x1f);
    bytes[10] = 0x70;
    let (_, m) = crate::load(&bytes).unwrap();
    assert_eq!(m.battery_ram().unwrap().len(), 8192 + 128);
}

#[test]
fn vrc_scanline_prescaler_carries_fraction_through_acknowledgement() {
    let mut m = board(24, 0, 8, 4);
    m.cpu_write(0xf000, 255);
    m.cpu_write(0xf001, 3);
    for gap in [114, 114, 113, 114, 114, 113] {
        clocks(&mut *m, gap - 1);
        assert!(!m.irq());
        m.cpu_clock();
        assert!(m.irq());
        m.cpu_write(0xf002, 0);
    }
}

#[test]
fn mmc5_registers_keep_physical_chr_bank_bits_when_mode_changes() {
    let mut i = info(5, 0, 16, 128);
    for (n, page) in i.chr_rom.as_chunks_mut::<1024>().0.iter_mut().enumerate() {
        page[1] = (n >> 8) as u8;
    }
    let mut m = create(&i).unwrap();
    for mode in 0..=3 {
        m.cpu_write(0x5101, mode);
        m.cpu_write(0x5130, 1);
        let width = 8 >> mode;
        m.cpu_write(0x5120 + width - 1, 5);
        m.cpu_write(0x5130, 0);
        let first = (261 * width) & 1023;
        for page in 0..width {
            let offset = page * 1024;
            let bank = u16::from_le_bytes([m.ppu_peek(offset), m.ppu_peek(offset + 1)]);
            assert_eq!(bank, first + page);
        }
    }
    m.cpu_write(0x5101, 3);
    m.cpu_write(0x5127, 0x56);
    m.cpu_write(0x5101, 0);
    assert_eq!(m.ppu_peek(0), 0x50);
}

#[test]
fn mmc5_split_substitutes_only_inside_threshold_and_keeps_sprite_fetches() {
    let mut m = board(5, 0, 8, 16);
    m.cpu_write(0x5104, 2);
    m.cpu_write(0x5c22, 0x37); // scroll Y=8, screen column 2
    m.cpu_write(0x5fc0, 0x08); // top right quadrant uses palette 2
    m.cpu_write(0x5104, 0);
    m.cpu_write(0x5105, 0xff);
    m.cpu_write(0x5106, 0xea);
    m.cpu_write(0x5200, 0x83);
    m.cpu_write(0x5201, 8);
    m.cpu_write(0x5202, 5);
    m.snoop_cpu_write(0x2001, 24);
    for _ in 0..3 {
        m.ppu_bus_address(0x204f);
    }
    assert_eq!(m.ppu_read(0x204f), 0x37);
    m.ppu_bus_address(0x23c7);
    assert_eq!(m.ppu_read(0x23c7), 0xaa);
    m.ppu_bus_address(0x1011);
    assert_eq!(m.ppu_read(0x1011), 20);
    m.ppu_bus_address(0x1019);
    m.ppu_bus_address(0x2050);
    assert_eq!(m.ppu_read(0x2050), 0xea);
    m.cpu_write(0x5200, 0xc3);
    assert_eq!(m.ppu_read(0x2050), 0); // column 3 now on the split side
    m.cpu_write(0x5104, 2);
    assert_eq!(m.ppu_read(0x2050), 0xea);
    m.cpu_write(0x5104, 0);
    m.snoop_cpu_write(0x2001, 0);
    assert_eq!(m.ppu_read(0x2050), 0xea);
    assert_ne!(m.cpu_peek(0x5204) & 64, 0); // independent scanline detector
}
#[test]
fn datach_external_clock_follows_ppu_pins_and_retains_main_eeprom() {
    let mut i = info(157, 0, 8, 0);
    i.prg_nvram_size = 128;
    let mut m = create(&i).unwrap();
    // Main EEPROM SCL stays low. PA10 selects two CHR registers that
    // supply opposite levels on the external EEPROM SCL pin.
    m.cpu_write(0x8000, 0);
    m.cpu_write(0x8001, 8);
    m.cpu_write(0x800d, 64);
    m.ppu_bus_address(0x400);
    m.cpu_write(0x800d, 0);
    m.ppu_bus_address(0);
    for byte in [0x36u8 << 1, 0xab] {
        for bit in (0..8).rev() {
            m.cpu_write(0x800d, ((byte >> bit) & 1) << 6);
            m.ppu_bus_address(0x400);
            m.ppu_bus_address(0);
        }
        m.cpu_write(0x800d, 64);
        m.ppu_bus_address(0x400);
        assert_eq!(m.cpu_read(0x6000, 255) & 16, 0);
        m.ppu_bus_address(0);
    }
    m.cpu_write(0x800d, 0);
    m.ppu_bus_address(0x400);
    m.cpu_write(0x800d, 64);
    let save = m.battery_ram().unwrap();
    assert_eq!(save[256 + 0x36], 0xab);
    assert!(save[..256].iter().all(|&v| v == 0xff));
    for high in [false, true, false] {
        m.set_barcode_sensor(high);
        assert_eq!(m.cpu_read(0x7000, 0xff) & 8, u8::from(high) << 3);
    }
}
#[test]
fn five_b_noise_and_envelope_have_independent_gates() {
    let mut m = board(69, 0, 8, 2);
    let write = |m: &mut dyn Mapper, r, v| {
        m.cpu_write(0xc000, r);
        m.cpu_write(0xe000, v);
    };
    for (reg, v) in [(7, 0x3f), (8, 0x10), (11, 1), (12, 0), (13, 0x0d)] {
        write(&mut *m, reg, v);
    }
    let start = m.audio_output();
    clocks(&mut *m, 16 * 16);
    let mid = m.audio_output();
    clocks(&mut *m, 16 * 48);
    let peak = m.audio_output();
    assert!(start < mid && mid < peak);
    clocks(&mut *m, 2048);
    assert_eq!(m.audio_output(), peak);
    write(&mut *m, 7, 0x37);
    write(&mut *m, 6, 1); // tone bypass, channel A uses noise
    let mut silent = false;
    let mut loud = false;
    for _ in 0..4096 {
        m.cpu_clock();
        silent |= m.audio_output() == 0.;
        loud |= m.audio_output() == peak;
    }
    assert!(silent && loud);
}

#[test]
fn vrc7_custom_patch_releases_all_six_voices() {
    let mut m = board(85, 2, 8, 4);
    let write = |m: &mut dyn Mapper, r, v| {
        m.cpu_write(0x9010, r);
        m.cpu_write(0x9030, v);
    };
    for (r, v) in [0x01, 0x21, 0x3f, 0, 0xf0, 0xf0, 0x0f, 0x0f]
        .into_iter()
        .enumerate()
    {
        write(&mut *m, r as u8, v);
    }
    for ch in 0..6 {
        write(&mut *m, 0x10 + ch, 0x81);
        write(&mut *m, 0x20 + ch, 0x19);
        assert!((0..2000).any(|_| {
            m.cpu_clock();
            m.audio_output().abs() > 0.001
        }));
        write(&mut *m, 0x20 + ch, 9);
        clocks(&mut *m, 10000);
        assert_eq!(m.audio_output(), 0.);
    }
}
