//! The shortcuts in `spans` against `tick`, dot for dot.

use super::*;
use nes_cart::Mapper;

struct Random(u32);

impl Random {
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 >> 5
    }
}

/// A cartridge with CHR RAM, and a PPU at the end of its first frame.
fn setup(region: Region) -> (Ppu, Box<dyn Mapper>) {
    let mut rom = vec![0; 16 + 0x4000];
    rom[..5].copy_from_slice(b"NES\x1a\x01");
    let (_, cart) = nes_cart::load(&rom).unwrap();
    (Ppu::new(region), cart)
}

impl Ppu {
    /// Do something without the picture, which makes up most of the state.
    pub(crate) fn hide_picture(&mut self) -> Vec<u16> {
        std::mem::take(&mut self.frame)
    }

    pub(crate) fn show_picture(&mut self, picture: Vec<u16>) {
        self.frame = picture;
    }
}

/// Everything but the picture, which is compared once in a while.
fn registers(ppu: &mut Ppu) -> Vec<u8> {
    let picture = ppu.hide_picture();
    let bytes = bincode::serialize(&*ppu).unwrap();
    ppu.show_picture(picture);
    bytes
}

#[test]
fn shortcuts_match_ticking_in_the_middle_of_anything() {
    for (seed, region) in [(1, Region::Ntsc), (2, Region::Pal), (3, Region::Dendy), (4, Region::Ntsc)] {
        let mut random = Random(0x9e37_79b9 ^ seed);
        // Dot by dot; one dot at a time but drawing late; as much as possible.
        let mut units: [_; 3] = std::array::from_fn(|_| setup(region));
        units[0].0.plain = true;
        // Busy patterns with holes, so that sprites hit and miss.
        for a in 0..0x3000u16 {
            let value = (random.next() & random.next()) as u8;
            for (_, cart) in &mut units {
                cart.ppu_write(a, value);
            }
        }
        let mut now = 0;
        let mut hits = 0;
        for step in 0..60_000 {
            let dots = match random.next() % 8 {
                0 => random.next() % 700,
                1 => 8 * (random.next() % 5),
                _ => random.next() % 20,
            };
            let from = now;
            now += i64::from(dots) * units[0].0.divider + i64::from(random.next() % 3);
            let action = random.next() % 64;
            let value = random.next() as u8;
            for (i, (ppu, cart)) in units.iter_mut().enumerate() {
                if i == 1 {
                    // As for a board in step with the CPU: a dot or two per call.
                    for t in from..now {
                        ppu.run_until(t, &mut **cart);
                    }
                }
                ppu.run_until(now, &mut **cart);
                ppu.draw_waiting_pixels();
            }
            let expected = registers(&mut units[0].0);
            for (i, (ppu, _)) in units.iter_mut().enumerate() {
                assert!(registers(ppu) == expected, "{region:?} step {step}: way {i} differs at dot {}", ppu.dot);
            }
            hits += u32::from(units[0].0.sprite_flags & SPRITE_ZERO_HIT != 0);
            for (ppu, cart) in &mut units {
                match action {
                    0..=7 => ppu.write_register(action as u16, value, &mut **cart),
                    8..=11 => ppu.write_register(1, 0x1e, &mut **cart),
                    12 => ppu.write_register(1, 0, &mut **cart),
                    13..=15 => _ = ppu.read_register([2, 4, 7][action as usize - 13], &mut **cart),
                    // New sprites and another chance for the once-per-frame flags.
                    16..=31 => {
                        let mut scatter = Random(0x1000_0001 + step);
                        ppu.oam.fill_with(|| scatter.next() as u8);
                        ppu.oam[0] = (ppu.scanline as u8).wrapping_sub(value & 7);
                        ppu.oam_addr = 0;
                        ppu.sprite_flags = 0;
                        ppu.next_sprite_flags = 0;
                        ppu.pace = Pace::Unknown;
                    }
                    _ => {}
                }
            }
            if step % 500 == 0 {
                assert!(units[0].0.frame == units[1].0.frame, "{region:?} step {step}: late drawing");
                assert!(units[0].0.frame == units[2].0.frame, "{region:?} step {step}: tiles at once");
            }
        }
        assert!(hits > 1000, "too few sprite 0 hits to mean anything: {hits}");
    }
}

/// `next_event` may be early but never late, or an NMI would come late.
#[test]
fn nothing_shows_before_the_announced_event() {
    for region in [Region::Ntsc, Region::Pal, Region::Dendy] {
        let (mut ppu, mut cart) = setup(region);
        ppu.write_register(0, CTRL_NMI_ENABLE, &mut *cart);
        ppu.write_register(1, MASK_RENDERING, &mut *cart);
        let mut early = 0;
        for _ in 0..4 * 89_342 {
            let announced = ppu.next_event();
            let before = (ppu.nmi_output(), ppu.frame_count);
            ppu.run_until(ppu.master_clock + ppu.divider, &mut *cart);
            if (ppu.nmi_output(), ppu.frame_count) != before {
                assert!(announced <= ppu.master_clock, "{region:?} line {}: event not announced", ppu.scanline);
            } else if announced <= ppu.master_clock {
                early += 1;
            }
        }
        assert!(early <= 8, "{region:?}: {early} false alarms");

        // An announcement made long before must hold, too.
        for _ in 0..6 {
            let announced = ppu.next_event();
            let before = (ppu.nmi_output(), ppu.frame_count);
            ppu.run_until(announced - 1, &mut *cart);
            assert_eq!((ppu.nmi_output(), ppu.frame_count), before, "{region:?}");
            ppu.run_until(announced + 2 * ppu.divider, &mut *cart);
        }
    }
}

/// Which bytes of the pattern tables a sprite shows, by the rules of
/// <https://www.nesdev.org/wiki/PPU_OAM>, bytes 1 and 2: an 8x16 sprite takes its
/// table from bit 0 of the tile number and not from $2000, its upper half from the
/// even tile and its lower half from the odd one, and flipping it vertically also
/// swaps the two halves.
#[test]
fn sprites_show_the_tiles_the_wiki_names() {
    const X: usize = 100;
    const TOP: usize = 50;
    let mut random = Random(0x51ed_270b);
    let patterns: Vec<u8> = (0..0x2000).map(|_| random.next() as u8).collect();
    for (tall, table_bit, tile, flip) in (0..64u8).map(|i| {
        let flip = if i & 8 != 0 { ATTR_FLIP_V } else { 0 } | if i & 16 != 0 { ATTR_FLIP_H } else { 0 };
        (i & 1 != 0, i & 2 != 0, if i & 32 != 0 { 0xfe } else { 0x42 } | i >> 2 & 1, flip)
    }) {
        for plain in [false, true] {
            let (mut ppu, mut cart) = setup(Region::Ntsc);
            ppu.plain = plain;
            (0..).zip(&patterns).for_each(|(addr, &byte)| cart.ppu_write(addr, byte));
            ppu.palette = [0x0f; 32];
            ppu.palette[0x11..0x14].copy_from_slice(&[0x01, 0x02, 0x03]);
            ppu.oam = [0xff; 256];
            // The Y coordinate is that of the line before the sprite.
            ppu.oam[..4].copy_from_slice(&[TOP as u8 - 1, tile, flip, X as u8]);
            let ctrl = if tall { CTRL_SPRITE_SIZE } else { 0 } | if table_bit { CTRL_SPRITE_TABLE } else { 0 };
            ppu.write_register(0, ctrl, &mut *cart);
            ppu.write_register(1, MASK_SHOW_SPRITES, &mut *cart);
            ppu.run_until(2 * 341 * 262 * 4, &mut *cart);

            let height = if tall { 16 } else { 8 };
            let shown = |x: usize, y: usize| {
                if !(X..X + 8).contains(&x) || !(TOP..TOP + height).contains(&y) {
                    return 0x0f;
                }
                let row = if flip & ATTR_FLIP_V != 0 { height - 1 - (y - TOP) } else { y - TOP };
                let bit = if flip & ATTR_FLIP_H != 0 { x - X } else { 7 - (x - X) };
                let number = usize::from(tile);
                let address = match (tall, table_bit) {
                    (true, _) => (number & 1) << 12 | (number & 0xfe | row >> 3) << 4 | row & 7,
                    (false, table) => usize::from(table) << 12 | number << 4 | row,
                };
                match patterns[address] >> bit & 1 | (patterns[address + 8] >> bit & 1) << 1 {
                    0 => 0x0f,
                    color => color.into(),
                }
            };
            for (i, &pixel) in ppu.frame.iter().enumerate() {
                let (x, y) = (i % WIDTH, i / WIDTH);
                assert_eq!(pixel, shown(x, y), "$2000={ctrl:02x} tile {tile:02x} attributes {flip:02x} at {x},{y}");
            }
        }
    }
}

/// <https://www.nesdev.org/wiki/PPU_registers>, $2001: the leftmost 8 pixels of
/// the background and of the sprites can be hidden, each for itself.
#[test]
fn the_left_eight_pixels_are_hidden_by_their_own_bits() {
    for mask in (0..4).map(|i| MASK_RENDERING | i << 1) {
        for plain in [false, true] {
            let (mut ppu, mut cart) = setup(Region::Ntsc);
            ppu.plain = plain;
            // Tile 0 is empty and tile 1 full. Nametable and attributes choose tile 1.
            (0x10..0x18).chain(0x2000..0x23c0).for_each(|addr| cart.ppu_write(addr, if addr < 0x2000 { 0xff } else { 1 }));
            ppu.palette = [0x0f; 32];
            (ppu.palette[1], ppu.palette[0x11]) = (0x21, 0x16);
            ppu.oam = [0xff; 256];
            ppu.oam[..8].copy_from_slice(&[99, 1, 0, 4, 99, 1, 0, 0]);
            ppu.write_register(1, mask, &mut *cart);
            ppu.run_until(2 * 341 * 262 * 4, &mut *cart);
            let (background, sprites) = (mask & MASK_SHOW_BG_LEFT != 0, mask & MASK_SHOW_SPRITES_LEFT != 0);
            for x in 0..16 {
                let expected = match x {
                    0..=7 if sprites => 0x16,
                    8..=11 => 0x16,
                    0..=7 if !background => 0x0f,
                    _ => 0x21,
                };
                assert_eq!(ppu.frame[100 * WIDTH + x], expected, "$2001={mask:02x}, x={x}, plain={plain}");
            }
        }
    }
}

/// <https://www.nesdev.org/wiki/PPU_registers>, $2001: bit 5 emphasises red and bit 6
/// green, on PAL and Dendy consoles the other way round, and bit 7 always blue.
#[test]
fn emphasis_bits_of_each_region() {
    let colors = crate::palette::ntsc_palette();
    let [red, green, blue] = [0, 1, 2];
    for (region, order) in [
        (Region::Ntsc, [red, green, blue]),
        (Region::Pal, [green, red, blue]),
        (Region::Dendy, [green, red, blue]),
    ] {
        for (bit, strongest) in (5..8).zip(order) {
            for rendering in [0, MASK_RENDERING] {
                let (mut ppu, mut cart) = setup(region);
                ppu.palette = [0x10; 32]; // a grey, so that nothing but the emphasis gives colour
                ppu.write_register(1, 1 << bit | rendering, &mut *cart);
                ppu.run_until(2 * 341 * 312 * 5, &mut *cart);
                let pixel = ppu.frame[100 * WIDTH + 100];
                let [_, rgb @ ..] = colors[usize::from(pixel)].to_be_bytes();
                let others = (0..3).filter(|&i| i != strongest).map(|i| rgb[i]).max().unwrap();
                assert!(rgb[strongest] > others, "{region:?} bit {bit}: {rgb:?}");
            }
        }
    }
}
