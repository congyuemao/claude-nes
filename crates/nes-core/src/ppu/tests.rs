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
