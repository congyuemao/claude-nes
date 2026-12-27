use super::create;
use crate::rom::{parse, Mirroring, RomInfo};
use crate::Mapper;

// Every 8 KiB PRG page and 1 KiB CHR page identifies itself. The last
// byte of each PRG page is a conflict-safe ($FF) location for latch writes.
fn image(mapper: u16, sub: u8, prg: u8, chr: u8) -> Vec<u8> {
    let chr_start = 16 + prg as usize * 0x4000;
    let mut bytes = vec![0; chr_start + chr as usize * 0x2000];
    bytes[..4].copy_from_slice(b"NES\x1a");
    bytes[4] = prg;
    bytes[5] = chr;
    bytes[6] = (mapper << 4) as u8;
    bytes[7] = (mapper as u8 & 0xf0) | 8;
    bytes[8] = sub << 4 | (mapper >> 8) as u8;
    if chr == 0 {
        bytes[11] = 7;
    }
    for (i, bank) in bytes[16..chr_start].as_chunks_mut::<0x2000>().0.iter_mut().enumerate() {
        bank.fill(i as u8);
        bank[0x1fff] = 0xff;
    }
    for (i, bank) in bytes[chr_start..].as_chunks_mut::<0x400>().0.iter_mut().enumerate() {
        bank.fill(i as u8);
    }
    bytes
}

pub(super) fn info(mapper: u16, sub: u8, prg: u8, chr: u8) -> RomInfo {
    parse(&image(mapper, sub, prg, chr)).unwrap()
}

fn board(mapper: u16, sub: u8, prg: u8, chr: u8) -> Box<dyn Mapper> {
    create(&info(mapper, sub, prg, chr)).unwrap()
}

pub(super) fn write_mmc1(m: &mut dyn Mapper, addr: u16, data: u8) {
    for bit in 0..5 {
        m.cpu_clock();
        m.cpu_clock();
        m.cpu_write(addr, (data >> bit) & 1);
    }
}

fn prg(cart: &mut dyn Mapper) -> [u8; 4] {
    [0x8000, 0xa000, 0xc000, 0xe000].map(|addr| cart.cpu_read(addr, 0xad))
}

fn chr(cart: &mut dyn Mapper) -> [u8; 8] {
    [0, 1, 2, 3, 4, 5, 6, 7].map(|page| cart.ppu_read(page * 0x400))
}

#[test]
fn uxrom_and_cnrom_bus_conflicts_follow_submapper() {
    for sub in [0, 1, 2] {
        let mut ux = board(2, sub, 8, 0);
        ux.cpu_write(0xa000, 3); // ROM drives 1
        let selected = if sub == 2 { 2 } else { 6 };
        assert_eq!(prg(&mut *ux), [selected, selected + 1, 14, 15]);
        let mut cn = board(3, sub, 2, 4);
        cn.cpu_write(0xa000, 3);
        assert_eq!(cn.ppu_read(0), if sub == 2 { 8 } else { 24 });
        assert_eq!(prg(&mut *cn), [0, 1, 2, 3]);
    }
}

#[test]
fn axrom_conflict_applies_to_both_prg_and_ciram() {
    for sub in [0, 2] {
        let mut m = board(7, sub, 8, 0);
        m.ppu_write(0x2000, 0x33);
        m.cpu_write(0xbfff, 0x13);
        assert_eq!(prg(&mut *m), [12, 13, 14, 15]);
        m.ppu_write(0x2c00, 0x44);
        assert_eq!(m.ppu_read(0x2000), 0x44);
        m.cpu_write(0x8000, 0x11); // ROM drives 12, clears both select bits
        assert_eq!(m.cpu_read(0x8000, 0), if sub == 2 { 0 } else { 4 });
        assert_eq!(m.ppu_read(0x2c00), if sub == 2 { 0x33 } else { 0x44 });
    }
}

#[test]
fn color_dreams_uses_opposite_nibbles_to_gxrom() {
    let mut m = board(11, 0, 8, 8);
    m.cpu_write(0x8000, 0x52);
    assert_eq!((m.cpu_read(0x8000, 0), m.ppu_read(0)), (8, 40));
    let mut conflict = board(11, 2, 8, 8);
    conflict.cpu_write(0xa000, 0x53);
    assert_eq!((conflict.cpu_read(0x8000, 0), conflict.ppu_read(0)), (4, 0));
}

#[test]
fn cprom_can_alias_first_page_or_select_any_upper_ram_page() {
    let mut m = board(13, 0, 2, 0);
    m.ppu_write(0x40, 0x90);
    for bank in 1..4 {
        m.cpu_write(0xffff, bank);
        m.ppu_write(0x1040, bank);
        assert_eq!(m.ppu_read(0x40), 0x90);
    }
    for bank in 1..4 {
        m.cpu_write(0xffff, bank);
        assert_eq!(m.ppu_read(0x1040), bank);
    }
    m.cpu_write(0x8000, 3); // ROM drives 0
    assert_eq!(m.ppu_read(0x1040), 0x90);
}

#[test]
fn bnrom_and_nina001_decode_different_writes() {
    for (sub, chr_size) in [(2, 4), (0, 1), (0, 0)] {
        let mut m = board(34, sub, 8, chr_size);
        m.cpu_write(0x7ffd, 1);
        assert_eq!(m.cpu_read(0x8000, 0), 0);
        m.cpu_write(0xa000, 3);
        assert_eq!(prg(&mut *m), [4, 5, 6, 7]);
    }
    for (sub, chr_size) in [(1, 1), (0, 4)] {
        let mut m = board(34, sub, 4, chr_size);
        m.cpu_write(0x7ffd, 0x81);
        m.cpu_write(0x7ffe, 0x12);
        m.cpu_write(0x7fff, 0x15);
        m.cpu_write(0xffff, 0);
        assert_eq!(m.cpu_read(0x7ffd, 0), 0x81);
        assert_eq!(m.cpu_read(0x7fff, 0), 0x15);
        assert_eq!(m.cpu_read(0x8000, 0), 4);
        assert_eq!(m.ppu_read(0), 8 % (chr_size * 8));
        assert_eq!(m.ppu_read(0x1000), 20 % (chr_size * 8));
    }
}

#[test]
fn gxrom_and_jaleco140_decode_their_respective_latches() {
    for (mapper, right, wrong) in [(66, 0xbfff, 0x6000), (140, 0x7fff, 0xffff)] {
        let mut m = board(mapper, 0, 8, 4);
        m.cpu_write(right, 0x32);
        m.cpu_write(wrong, 0);
        assert_eq!(prg(&mut *m), [12, 13, 14, 15]);
        assert_eq!(m.ppu_read(0x400), 17);
    }
    let mut gx = board(66, 0, 8, 4);
    gx.cpu_write(0xa000, 0x33);
    assert_eq!((gx.cpu_read(0x8000, 0), gx.ppu_read(0)), (0, 8));
}

#[test]
fn bnrom_bus_conflict_applies_to_nes2_images_only() {
    // Page 0 holds zeros at $8000, so a conflicting write selects bank 0.
    let mut nes2 = board(34, 0, 8, 0);
    nes2.cpu_write(0x8000, 3);
    assert_eq!(prg(&mut *nes2)[0], 0);
    let mut img = image(34, 0, 8, 0);
    img[7] &= 0xf0;
    img[8..16].fill(0);
    let mut ines1 = create(&parse(&img).unwrap()).unwrap();
    ines1.cpu_write(0x8000, 3);
    assert_eq!(prg(&mut *ines1), [12, 13, 14, 15]);
}

#[test]
fn gxrom_bus_conflict_applies_to_nes2_images_only() {
    // Page 0's bytes are 0 except its last, so a write there is masked to 0.
    let mut nes2 = board(66, 0, 8, 4);
    nes2.cpu_write(0x8000, 0x11);
    assert_eq!(prg(&mut *nes2)[0], 0);
    let mut img = image(66, 0, 8, 4);
    img[7] &= 0xf0;
    img[8..16].fill(0);
    let mut ines1 = create(&parse(&img).unwrap()).unwrap();
    ines1.cpu_write(0x8000, 0x11);
    assert_eq!((prg(&mut *ines1)[0], ines1.ppu_read(0)), (4, 8));
}

#[test]
fn ines1_gxrom_also_answers_the_jaleco_140_port_when_no_ram_is_there() {
    let mut img = image(66, 0, 8, 4);
    img[7] &= 0xf0;
    img[8..16].fill(0);
    let mut ines1 = create(&parse(&img).unwrap()).unwrap();
    ines1.cpu_write(0x6000, 0x32);
    assert_eq!((prg(&mut *ines1), ines1.ppu_read(0x400)), ([12, 13, 14, 15], 17));
    // With battery RAM at $6000-$7FFF the write only reaches the RAM.
    img[6] |= 2;
    let mut battery = create(&parse(&img).unwrap()).unwrap();
    let before = prg(&mut *battery);
    battery.cpu_write(0x6000, 0x32);
    assert_eq!((prg(&mut *battery), battery.cpu_read(0x6000, 0)), (before, 0x32));
    // A NES 2.0 GxROM decodes nothing there.
    let mut nes2 = board(66, 0, 8, 4);
    let before = prg(&mut *nes2);
    nes2.cpu_write(0x6000, 0x32);
    assert_eq!(prg(&mut *nes2), before);
}

#[test]
fn ines1_g101_images_get_work_ram() {
    let mut img = image(32, 0, 8, 16);
    img[7] &= 0xf0;
    img[8..16].fill(0);
    let mut ines1 = create(&parse(&img).unwrap()).unwrap();
    ines1.cpu_write(0x7123, 0x5a);
    assert_eq!(ines1.cpu_read(0x7123, 0xad), 0x5a);
    // A NES 2.0 header without PRG RAM keeps open bus there.
    let mut nes2 = board(32, 0, 8, 16);
    nes2.cpu_write(0x7123, 0x5a);
    assert_eq!(nes2.cpu_read(0x7123, 0xad), 0xad);
}

#[test]
fn only_ines1_mapper33_images_become_tc0690() {
    let mut img = image(33, 0, 8, 8);
    img[7] &= 0xf0;
    img[8..16].fill(0);
    let mut ines1 = create(&parse(&img).unwrap()).unwrap();
    ines1.cpu_write(0xc002, 0);
    assert_eq!(ines1.name(), "Taito TC0690");
    let mut nes2 = board(33, 0, 8, 8);
    nes2.cpu_write(0xc002, 0);
    assert_eq!(nes2.name(), "Taito TC0190");
}

#[test]
fn camerica_fire_hawk_mirroring_and_prg_have_separate_decodes() {
    for sub in [0, 1] {
        let mut m = board(71, sub, 8, 0);
        m.cpu_write(0xc010, 3);
        m.cpu_write(0x9000, 0x10);
        assert_eq!(prg(&mut *m), [6, 7, 14, 15]);
        let mirroring = if sub == 1 {
            Mirroring::SingleScreenB
        } else {
            Mirroring::Horizontal
        };
        assert_eq!(m.base().mirroring, mirroring);
    }
    let mut bytes = image(71, 0, 8, 0);
    bytes[7] &= !8;
    let (_, mut legacy) = crate::load(&bytes).unwrap();
    legacy.cpu_write(0x8000, 0);
    assert_eq!(legacy.base().mirroring, Mirroring::Horizontal);
    legacy.cpu_write(0x9000, 0x10);
    assert_eq!(legacy.base().mirroring, Mirroring::SingleScreenB);
}

#[test]
fn nina006_uses_mirrors_in_expansion_space_only() {
    let mut m = board(79, 0, 4, 8);
    for addr in [0x4100, 0x5fff] {
        m.cpu_write(addr, 0x0d);
        for ignored in [0x4000, 0x5eff, 0x6100, 0xc100] {
            m.cpu_write(ignored, 0);
        }
        assert_eq!((m.cpu_read(0x8000, 0), m.ppu_read(0)), (4, 40));
        m.cpu_write(addr, 0);
    }
}

#[test]
fn j87_chr_bank_bits_are_swapped() {
    let mut m = board(87, 0, 2, 4);
    for (value, bank) in [(0, 0), (1, 2), (2, 1), (3, 3)] {
        m.cpu_write(0x6123, value);
        assert_eq!(m.ppu_read(0), bank * 8);
        assert_eq!(m.cpu_read(0x6123, 0xea), 0xea);
    }
}

#[test]
fn un1rom_and_unrom180_have_distinct_prg_wiring() {
    let mut un1 = board(94, 0, 8, 0);
    un1.cpu_write(0xffff, 0xf6);
    assert_eq!(prg(&mut *un1), [10, 11, 14, 15]);
    let mut inverted = board(180, 0, 8, 0);
    inverted.cpu_write(0x9fff, 5);
    assert_eq!(prg(&mut *inverted), [0, 1, 10, 11]);
    inverted.cpu_write(0xa000, 7); // ROM drives 1
    assert_eq!(prg(&mut *inverted), [0, 1, 2, 3]);
}

#[test]
fn protected_cnrom_compares_both_pins_after_bus_conflict() {
    for sub in 4..=7 {
        let mut m = board(185, sub, 2, 1);
        for latch in 0..4 {
            m.cpu_write(0xffff, latch);
            let expected = if latch == sub - 4 { 1 } else { 0xff };
            assert_eq!(m.ppu_read(0x400), expected);
            assert_eq!(m.ppu_peek(0x400), expected);
        }
        m.cpu_write(0xa000, 3); // ROM drives 1
        assert_eq!(m.ppu_read(0x400), if sub == 5 { 1 } else { 0xff });
        m.ppu_write(0x2000, 0x66);
        assert_eq!(m.ppu_read(0x2000), 0x66);
    }
}

#[test]
fn unknown_cnrom_security_probe_is_rearmed_on_reset() {
    let mut m = board(185, 0, 2, 1);
    for soft in [false, true] {
        m.reset(soft);
        assert_eq!(m.ppu_peek(0), 0xff);
        assert_eq!(m.ppu_read(0x2000), 0);
        assert_eq!(
            [m.ppu_read(0), m.ppu_read(0), m.ppu_read(0)],
            [0xff, 0xff, 0]
        );
    }
}

#[test]
fn ines_cnrom_with_a_single_chr_bank_is_the_protected_board() {
    let ines = |chr| {
        let mut bytes = image(3, 0, 2, chr);
        bytes[7] = 0;
        create(&parse(&bytes).unwrap()).unwrap()
    };
    let mut m = ines(1);
    assert_eq!(m.name(), "CNROM (185)");
    // Unknown image: the startup probe sees CHR disabled, then CHR stays on.
    assert_eq!(
        [m.ppu_read(0x400), m.ppu_read(0x400), m.ppu_read(0x400)],
        [0xff, 0xff, 1]
    );
    // More CHR, or a NES 2.0 header, keeps plain CNROM.
    assert_eq!(ines(4).name(), "CNROM");
    assert_eq!(board(3, 0, 2, 1).name(), "CNROM");
}

#[test]
fn restored_subpage_roms_still_mirror_inside_the_bank_window() {
    let mut i = info(0, 0, 2, 1);
    i.prg_rom.truncate(768);
    i.chr_rom.truncate(384);
    i.prg_rom[17] = 0xa5;
    i.chr_rom[3] = 0x7e;
    let mut cart = create(&i).unwrap();
    let saved = cart.save_state();
    cart.load_state(&saved).unwrap();
    assert_eq!(cart.cpu_peek(0x8000 + 768 + 17), 0xa5);
    assert_eq!(cart.ppu_peek(384 + 3), 0x7e);
}

#[test]
fn every_supported_mapper_restores_memory_and_keeps_rom_allocations() {
    for &id in super::SUPPORTED {
        let mut cart = board(id, 0, 8, 4);
        let rom = cart.base().prg_rom.as_ptr();
        let chr = cart.base().chr.as_ptr();
        let chr_is_ram = cart.base().chr_is_ram;
        cart.base_mut().ciram[0] = 0x37;
        cart.base_mut().set_prg_8k(0, 3);
        let saved = cart.save_state();
        assert!(
            saved.len() < cart.base().prg_rom.len(),
            "mapper {id} serialized PRG ROM"
        );
        cart.base_mut().ciram[0] = 0x84;
        cart.base_mut().set_prg_8k(0, 6);
        assert!(cart.load_state(&saved[..saved.len() - 1]).is_err());
        assert_eq!(cart.base().ciram[0], 0x84);
        cart.load_state(&saved).unwrap();
        assert_eq!(cart.base().ciram[0], 0x37);
        assert_eq!(cart.base().prg_map[0], 3 * 0x2000);
        assert_eq!(cart.base().prg_rom.as_ptr(), rom);
        if !chr_is_ram {
            assert_eq!(cart.base().chr.as_ptr(), chr);
        }
        assert_eq!(cart.save_state(), saved, "mapper {id}");
    }
}

mod hooks;
mod asic;
mod boards;
mod cabinet;
mod expansion;
mod latch_boards;
mod mmc;
mod multicart;
mod saves;
mod sound;
mod state;
