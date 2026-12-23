//! Imported states must be safe to run even when their contents are damaged.
use super::*;
use crate::{NtSource, SUPPORTED};

#[test]
fn invalid_bank_offsets_and_nametable_pages_are_rejected() {
    let mut live = board(0, 0, 2, 1);
    let mut other = board(0, 0, 2, 1);
    for change in [
        |b: &mut crate::CartBase| b.prg_map[1] = usize::MAX,
        |b: &mut crate::CartBase| b.chr_map[4] = 1,
        |b: &mut crate::CartBase| b.prg_ram_offset = usize::MAX,
        |b: &mut crate::CartBase| b.nt_map[0] = NtSource::Ciram(2),
        |b: &mut crate::CartBase| b.nt_map[1] = NtSource::Chr(u32::MAX),
    ] {
        other.load_state(&live.save_state()).unwrap();
        change(other.base_mut());
        assert!(live.load_state(&other.save_state()).is_err());
    }
}

fn exercise(m: &mut dyn Mapper, random: &mut impl FnMut() -> u32) {
    for _ in 0..48 {
        let bits = random();
        let addr = 0x4020 + bits as u16 % 0xbfe0;
        let ppu = (bits >> 16) as u16 % 0x3f00;
        let value = (bits >> 8) as u8;
        m.cpu_clock();
        m.ppu_bus_address(ppu);
        m.cpu_peek(addr);
        m.cpu_read(addr, value);
        m.snoop_cpu_write(0x2000 | (addr & 0x1fff), value);
        m.cpu_write(addr, value);
        m.cpu_write(bits as u16 | 0x8000, value);
        m.ppu_peek(ppu);
        m.ppu_read(ppu);
        m.ppu_write(ppu, value);
        m.irq();
        m.audio_output();
    }
    m.battery_ram();
    m.bios_hook(&[0xff; 10]);
}

#[test]
fn corrupted_states_are_rejected_or_safe_to_run() {
    let mut seed = 0x62d1_c59bu32;
    let mut random = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed
    };
    // FDS uses a separate loader and is absent from SUPPORTED.
    for mapper in SUPPORTED.iter().copied().chain([20]) {
        let mut m = if mapper == 20 {
            let mut side = b"\x01*NINTENDO-HVC*".to_vec();
            side.resize(65500, 0);
            let (_, mut m) = crate::fds::load(&side, &[0; 8192]).unwrap();
            m.cpu_write(0x4023, 3);
            m.cpu_write(0x4025, 0x45);
            m
        } else {
            let mut i = info(mapper, 0, 2, 1);
            if mapper == 157 {
                i.prg_nvram_size = 128;
            }
            if matches!(mapper, 18 | 72 | 86 | 92) {
                i.misc_rom = vec![0, 0x5a, 0xa5, 0x69, 0x55, 0, 6, 0x40, 0];
            }
            create(&i).unwrap()
        };
        exercise(&mut *m, &mut random);
        let mut bytes = m.save_state();
        m.load_state(&bytes).unwrap();
        // Most bytes are RAM. Also target the registers before the CHR RAM trailer.
        let b = m.base();
        let end = bytes.len() - 8 - if b.chr_is_ram { b.chr.len() } else { 0 };
        let start = bincode::serialized_size(b).unwrap() as usize;
        for attempt in 0..64 {
            let range = match attempt % 4 {
                0 => 0..bytes.len(),
                1 => end.saturating_sub(64)..end,
                _ if end > start => start..end,
                _ => start.saturating_sub(144)..start,
            };
            let i = range.start + random() as usize % range.len();
            let old = bytes[i];
            bytes[i] ^= random() as u8 | 1;
            if m.load_state(&bytes).is_ok() {
                exercise(&mut *m, &mut random);
                m.reset(true);
            }
            bytes[i] = old;
        }
    }
}

#[test]
fn state_cannot_replace_the_live_battery_range() {
    let mut i = info(0, 0, 2, 1);
    i.battery = true;
    i.prg_ram_size = 8192;
    i.prg_nvram_size = 8192;
    let mut m = create(&i).unwrap();
    let mut other = create(&i).unwrap();
    let b = other.base_mut();
    b.battery = false;
    b.battery_offset = usize::MAX;
    b.battery_len = 1;
    b.prg_ram[8192] = 0x73;
    m.load_state(&other.save_state()).unwrap();
    assert_eq!(m.base().battery_offset, 8192);
    let save = m.battery_ram().unwrap();
    assert_eq!((save.len(), save[0]), (8192, 0x73));
}
