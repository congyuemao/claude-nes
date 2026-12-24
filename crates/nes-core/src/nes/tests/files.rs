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
