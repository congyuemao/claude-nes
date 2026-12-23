//! The console skips every hook a board leaves out of `Mapper::hooks`, so an
//! omitted hook must really do nothing, whatever the game writes.

use super::board;
use crate::{Mapper, PpuSync, SUPPORTED};

/// Panics if one of the omitted hooks of `cart` has an effect.
fn check_omitted(cart: &mut dyn Mapper, address: u16, label: &str) {
    let hooks = cart.hooks();
    let before = cart.save_state();
    if !hooks.cpu_clock {
        cart.cpu_clock();
    }
    if !hooks.ppu_bus_address {
        cart.ppu_bus_address(address & 0x3fff);
    }
    assert!(cart.save_state() == before, "{label}: an omitted hook changed the board");
    assert!(hooks.irq || !cart.irq(), "{label}: IRQ without the irq hook");
    assert!(hooks.audio || cart.audio_output() == 0.0, "{label}: sound without the audio hook");
}

#[test]
fn boards_declare_every_hook_they_use() {
    for &mapper in SUPPORTED {
        for sub in 0..=5 {
            let Ok(mut cart) = super::create(&super::info(mapper, sub, 8, 8)) else { continue };
            let label = format!("mapper {mapper}.{sub} ({})", cart.name());
            let mut random = 0x1234_5678u32;
            for step in 0..300 {
                random ^= random << 13;
                random ^= random >> 17;
                random ^= random << 5;
                let (address, value) = ((random >> 8) as u16, random as u8);
                if step % 8 == 0 {
                    check_omitted(&mut *cart, address, &label);
                }
                // Keep the hooks the board does use running between writes.
                let hooks = cart.hooks();
                for i in 0..4 {
                    if hooks.cpu_clock {
                        cart.cpu_clock();
                    }
                    if hooks.ppu_bus_address {
                        cart.ppu_bus_address((address >> 2 ^ i << 12) & 0x3fff);
                    }
                }
                cart.snoop_cpu_write(0x2000 | (address & 0x1fff), value);
                cart.cpu_write(address | 0x4020, value);
                cart.cpu_write(address | 0x8000, value);
            }
        }
    }
    // The helper itself notices: MMC3 without its hooks would be caught.
    let mut mmc3 = board(4, 0, 8, 8);
    let before = mmc3.save_state();
    mmc3.cpu_clock();
    assert!(mmc3.save_state() != before);
}

/// With `PpuSync::Loose` the console may move a run of PPU work past CPU
/// cycles, so the order of the two sides must not show between writes.
#[test]
fn loose_boards_do_not_notice_the_order() {
    let mut loose = 0;
    for &mapper in SUPPORTED {
        for sub in 0..=5 {
            let make = || super::create(&super::info(mapper, sub, 8, 8));
            let (Ok(mut mixed), Ok(mut apart)) = (make(), make()) else { continue };
            let label = format!("mapper {mapper}.{sub} ({})", mixed.name());
            let mut random = 0x0bad_cafeu32;
            let mut next = || {
                random ^= random << 13;
                random ^= random >> 17;
                random ^= random << 5;
                random >> 7
            };
            let cpu = |cart: &mut dyn Mapper, address: u16| {
                cart.cpu_clock();
                (cart.cpu_read(address | 0x4020, 0x5a), cart.irq(), cart.audio_output().to_bits())
            };
            let ppu = |cart: &mut dyn Mapper, address: u16| {
                let address = address % 0x3f00;
                cart.ppu_bus_address(address);
                cart.ppu_read(address)
            };
            for _ in 0..200 {
                // Registers can bind and release the two sides (MMC1).
                if mixed.hooks().ppu == PpuSync::Loose {
                    loose += 1;
                    let plan: [(u16, u16); 12] = std::array::from_fn(|_| (next() as u16, next() as u16));
                    let mixed_seen = plan.map(|(c, p)| (cpu(&mut *mixed, c), ppu(&mut *mixed, p)));
                    let cpu_seen = plan.map(|(c, _)| cpu(&mut *apart, c));
                    let ppu_seen = plan.map(|(_, p)| ppu(&mut *apart, p));
                    assert_eq!(mixed_seen.map(|seen| seen.0), cpu_seen, "{label}: CPU side");
                    assert_eq!(mixed_seen.map(|seen| seen.1), ppu_seen, "{label}: PPU side");
                    assert!(mixed.save_state() == apart.save_state(), "{label}: state");
                }
                let (address, value) = (next() as u16 | 0x4020, next() as u8);
                for cart in [&mut mixed, &mut apart] {
                    cart.cpu_write(address, value);
                    // Two clocks apart, or an MMC1 would ignore the second.
                    cart.cpu_clock();
                    cart.cpu_clock();
                    cart.cpu_write(address | 0x8000, value);
                }
            }
        }
    }
    assert!(loose > 20_000, "only {loose} rounds");
}

/// Zelda, Metroid and Final Fantasy: CHR RAM on an MMC1 whose upper CHR lines
/// switch the save RAM. As long as both banks agree there, fetches do nothing.
#[test]
fn mmc1_binds_the_ppu_only_while_the_chr_banks_disagree() {
    let mut info = super::info(1, 0, 8, 0);
    info.prg_ram_size = 0x4000; // SOROM
    let mut cart = super::create(&info).unwrap();
    for (chr, expected) in [([0, 1], PpuSync::Loose), ([0, 8], PpuSync::Strict), ([8, 9], PpuSync::Loose)] {
        super::write_mmc1(&mut *cart, 0x8000, 0x1f);
        super::write_mmc1(&mut *cart, 0xa000, chr[0]);
        super::write_mmc1(&mut *cart, 0xc000, chr[1]);
        assert_eq!(cart.hooks().ppu, expected, "{chr:?}");
    }
    super::write_mmc1(&mut *cart, 0xc000, 0);
    super::write_mmc1(&mut *cart, 0x8000, 0x0f); // one 8 KiB bank: A12 selects nothing
    assert_eq!(cart.hooks().ppu, PpuSync::Loose);
}

/// With `PpuSync::A12Counter` the console leaves out repeated A12 levels,
/// delivers CPU clocks in bulk and trusts `clocks_to_irq`.
#[test]
fn a12_counters_work_in_bulk() {
    let mut boards = 0;
    for &mapper in SUPPORTED {
        for sub in 0..=5 {
            let make = || super::create(&super::info(mapper, sub, 8, 8));
            let (Ok(mut each), Ok(mut bulk)) = (make(), make()) else { continue };
            if each.hooks().ppu != PpuSync::A12Counter {
                continue;
            }
            boards += 1;
            let label = format!("mapper {mapper}.{sub} ({})", each.name());
            let mut random = 0x7f4a_7c15u32;
            let mut next = || {
                random ^= random << 13;
                random ^= random >> 17;
                random ^= random << 5;
                random >> 7
            };
            let (mut level, mut waiting) = (None, 0);
            for _ in 0..4000 {
                let addr = (next() as u16 & 0x2fff) & if next() % 3 == 0 { 0x3fff } else { 0x2fff };
                let clocks = next() % 7;
                for _ in 0..clocks {
                    each.cpu_clock();
                }
                waiting += clocks;
                let before = each.irq();
                let left = each.clocks_to_irq();
                each.ppu_bus_address(addr);
                if each.irq() && !before {
                    assert_eq!(left, Some(1), "{label}: unannounced IRQ");
                }
                if level != Some(addr & 0x1000) {
                    level = Some(addr & 0x1000);
                    bulk.cpu_clocks(std::mem::take(&mut waiting));
                    bulk.ppu_bus_address(addr);
                }
                if next() % 8 == 0 {
                    bulk.cpu_clocks(std::mem::take(&mut waiting));
                    assert!(each.save_state() == bulk.save_state(), "{label}: state");
                    let (register, value) = ([0xc000, 0xc001, 0xe000, 0xe001][next() as usize % 4], next() as u8 & 7);
                    each.cpu_write(register, value);
                    bulk.cpu_write(register, value);
                }
            }
        }
    }
    assert!(boards > 5);
}
