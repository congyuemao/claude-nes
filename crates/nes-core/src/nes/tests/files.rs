//! Game files and battery files with anything in them: refused or run, never
//! a crash.

use super::boards::{for_each_case, page, thoroughness, Random};
use crate::load_game;

/// A header with sizes nobody would make, and a file that may not match it.
fn odd_file(random: &mut Random) -> Vec<u8> {
    let mapper = if random.below(16) == 0 { random.below(4096) as u16 } else { random.pick(nes_cart::SUPPORTED) };
    let mut rom = vec![0u8; 16];
    rom[..4].copy_from_slice(b"NES\x1a");
    rom[6] = (mapper << 4) as u8 | random.byte() & 15;
    rom[7] = mapper as u8 & 0xf0;
    if random.below(4) == 0 {
        rom[4] = random.below(5) as u8;
        rom[5] = random.below(5) as u8;
        rom[7] |= random.byte() & 3;
        rom[8] = random.pick(&[0, 1, 2, 4, 255]);
        rom[9] = random.byte() & 3;
        if random.below(8) == 0 {
            rom[12..].fill_with(|| random.byte());
        }
    } else {
        // A plain count, or exponent and multiplier: 1 to 7 * 2^17 bytes.
        let mut size = |plain: u32| {
            if random.below(2) == 0 {
                (random.below(plain) as u8, 0)
            } else {
                ((random.below(18) << 2 | random.below(4)) as u8, 15)
            }
        };
        let (prg, chr) = (size(9), size(9));
        rom[4] = prg.0;
        rom[5] = chr.0;
        rom[7] |= 8 | random.byte() & 3;
        rom[8] = random.pick(&[0, 0, 0, 1, 2, 3, 4, 5, 15]) << 4 | (mapper >> 8) as u8;
        rom[9] = chr.1 << 4 | prg.1;
        rom[10] = random.byte() & random.byte();
        rom[11] = random.byte() & random.byte();
        rom[12..].fill_with(|| random.byte());
    }
    let page = page(random, mapper);
    let length = match random.below(8) {
        0 => random.below(0x3000),
        1 => random.below(0x20000),
        _ => 0x40000 + random.below(0x40000),
    };
    rom.extend(page.iter().cycle().take(length as usize));
    if random.below(4) == 0 {
        // The sample ROM of the boards with speech.
        rom.extend([3, 0x5a, 0xa5, 0x69, 0x55]);
        rom.extend((0..random.below(300)).map(|_| random.byte()));
    }
    rom
}

fn try_file(seed: u32) -> bool {
    let mut random = Random(seed);
    let rom = odd_file(&mut random);
    let name = random.pick(&["Game.nes", "Game (E).nes", "", "((", "(E)("]);
    let Ok(mut nes) = load_game(&rom, name, None) else { return false };
    nes.enable_audio(48_000);
    let kept = nes.battery_ram().map(<[u8]>::to_vec);
    let length = random.pick(&[0, 1, 127, 128, 129, 255, 256, 2048, 8191, 8192, 8193, 32768, 65536, 1 << 20]);
    let _ = nes.load_battery_ram(&vec![0xa5; length]);
    if let Some(kept) = kept {
        // Its own file always fits.
        assert_eq!(nes.load_battery_ram(&kept), nes_cart::BatteryFit::Exact);
        assert_eq!(nes.battery_ram(), Some(&kept[..]));
    }
    for step in 0..6 {
        nes.run_cycles(random.below(12_000).into());
        for address in [0x2002, 0x4016, 0x5000, 0x6000, 0x8000, 0xffff] {
            nes.peek(address);
        }
        if step == 3 || nes.jammed {
            nes.reset();
        }
    }
    let state = nes.save_state();
    let mut other = load_game(&rom, name, None).unwrap();
    other.enable_audio(48_000);
    other.load_state(&state).unwrap();
    assert!(other.save_state() == state);
    true
}

#[test]
fn odd_files_are_refused_or_run() {
    let (rounds, from) = thoroughness();
    let count = if rounds == 0 { 150 } else { rounds * 1000 };
    let ran = std::sync::atomic::AtomicU32::new(0);
    for_each_case(count, |i| {
        let seed = (from * 1000 + i + 1).wrapping_mul(0x9e37_79b9) | 1;
        match std::panic::catch_unwind(|| try_file(seed)) {
            Ok(accepted) => _ = ran.fetch_add(accepted.into(), std::sync::atomic::Ordering::Relaxed),
            Err(_) => {
                let rom = odd_file(&mut Random(seed));
                panic!("seed {seed:#x}: header {:02x?}, {} bytes", &rom[4..16], rom.len());
            }
        }
    });
    let ran = ran.into_inner();
    assert!(ran > count / 2 && ran < count, "{ran} of {count} files ran");
}

/// A cartridge with a battery, from the last fields of an iNES 1.0 header.
fn with_battery(mapper: u8, trainer: bool) -> Vec<u8> {
    let mut rom = b"NES\x1a\x02\x00".to_vec();
    rom.extend([(mapper << 4) | 2 | u8::from(trainer) << 2, mapper & 0xf0]);
    rom.resize(16, 0);
    if trainer {
        rom.resize(16 + 512, 0x7a);
    }
    rom.resize(rom.len() + 0x8000, 0xea);
    rom
}

#[test]
fn a_short_battery_file_leaves_nothing_of_the_save_before() {
    // 153 has RAM that must not start with zeros, 159 an EEPROM.
    for (mapper, trainer) in [(0, false), (0, true), (1, false), (4, false), (153, false), (159, false)] {
        let rom = with_battery(mapper, trainer);
        let open = || load_game(&rom, "", None).unwrap();
        let new = open().battery_ram().unwrap().to_vec();
        assert_eq!(new.len() > 0x1000 && new[0x1000] == 0x7a, trainer);
        for length in [1, 100, new.len() - 1] {
            let short = vec![0x11; length];
            let expected = [&short[..], &new[length..]].concat();
            for before in [None, Some(0x55), Some(0xaa)] {
                let mut nes = open();
                if let Some(byte) = before {
                    let _ = nes.load_battery_ram(&vec![byte; new.len()]);
                }
                assert_eq!(nes.load_battery_ram(&short), nes_cart::BatteryFit::Partial);
                assert!(nes.battery_ram().unwrap() == expected, "mapper {mapper}, {length} bytes over {before:?}");
            }
        }
        // One that is too long has something for every byte.
        let mut nes = open();
        assert_eq!(nes.load_battery_ram(&vec![0x22; new.len() + 3]), nes_cart::BatteryFit::Partial);
        assert!(nes.battery_ram().unwrap().iter().all(|&byte| byte == 0x22));
        // A refused one changes nothing.
        assert_eq!(nes.load_battery_ram(&[]), nes_cart::BatteryFit::Refused);
        assert!(nes.battery_ram().unwrap().iter().all(|&byte| byte == 0x22));
    }
}

#[test]
fn a_state_goes_between_disk_files_with_and_without_a_header() {
    let side = |name: u8| {
        let mut side = b"\x01*NINTENDO-HVC*\x01".to_vec();
        side.extend([name; 3]);
        side.resize(65500, 0);
        side
    };
    let whole = |name| [&b"FDS\x1a\x01\0\0\0\0\0\0\0\0\0\0\0"[..], &side(name)].concat();
    let open = |file: &[u8]| load_game(file, "", Some(&[0xea; 0x2000])).unwrap();
    let (mut one, mut other) = (open(&side(b'A')), open(&whole(b'A')));
    assert_ne!(one.rom_crc32(), other.rom_crc32());
    assert_eq!((one.twin_crc32(), other.twin_crc32()), (Some(other.rom_crc32()), Some(one.rom_crc32())));
    for _ in 0..3 {
        one.run_frame();
    }
    let state = one.save_state();
    other.load_state(&state).unwrap();
    // The state it saves is its own again, for older versions too.
    let own = other.save_state();
    assert!(own[8..12] == other.rom_crc32().to_le_bytes() && own[12..] == state[12..]);
    one.load_state(&own).unwrap();
    assert!(one.save_state() == state);
    for file in [side(b'B'), whole(b'B')] {
        assert!(open(&file).load_state(&state).unwrap_err().contains("different ROM"));
    }
    assert_eq!(load_game(&with_battery(0, false), "", None).unwrap().twin_crc32(), None);
}
