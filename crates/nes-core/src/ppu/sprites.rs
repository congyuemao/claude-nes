//! Sprites: evaluation into secondary OAM (dots 1-256), pattern fetches into the
//! eight sprite slots (dots 257-320), and the per-pixel slot counters and shifters.

use nes_cart::Mapper;

use super::{Ppu, ATTR_FLIP_H, ATTR_FLIP_V, CTRL_SPRITE_SIZE, CTRL_SPRITE_TABLE, SPRITE_OVERFLOW};

impl Ppu {
    /// OAM row corruption as rendering starts: at dot 0 of the pre-render line, or
    /// on a render line where rendering has just been switched on.
    #[inline]
    pub(super) fn copy_oam_row_on_render_start(&mut self) {
        let starts_rendering = !self.prev_rendering_enabled || (self.scanline == self.prerender_line && self.dot == 0);
        let secondary_access = !(65..=256).contains(&self.dot) || self.dot & 1 == 0;
        if starts_rendering && self.rendering_enabled && secondary_access {
            // Switching from the primary to the secondary row address during
            // a DRAM refresh copies the whole row (8 primary bytes + 1 secondary).
            let src = (self.oam_addr >> 3) as usize;
            let dst = self.sec_oam_addr & 31;
            if src != dst {
                self.oam.copy_within(src * 8..src * 8 + 8, dst * 8);
                self.sec_oam[dst] = self.sec_oam[src];
            }
        }
    }

    /// Secondary OAM clear (dots 1-64) and sprite evaluation (dots 65-256) for the next
    /// scanline, one dot at a time, including the hardware's overflow-check bug.
    /// Follows nesdev "PPU sprite evaluation" (and Mesen's proven implementation).
    pub(super) fn sprite_eval_dot(&mut self) {
        let dot = self.dot;
        if dot < 65 {
            self.oam_copybuffer = 0xFF;
            if dot & 1 == 0 && self.sec_oam_addr < 32 {
                self.sec_oam[self.sec_oam_addr] = 0xFF;
                self.sec_oam_addr += 1;
            }
            return;
        }
        if dot == 65 {
            self.sprite0_added = false;
            self.sprite_in_range = false;
            self.overflow_bug_counter = 0;
            self.oam_copy_done = false;
        }
        if dot & 1 == 1 {
            self.oam_copybuffer = self.oam[self.oam_addr as usize];
            return;
        }
        let height: i32 = if self.ctrl & CTRL_SPRITE_SIZE != 0 { 16 } else { 8 };
        let line = self.scanline as i32;
        let value = self.oam_copybuffer as i32;
        let in_range = line >= value && line < value + height;
        let old_addr = self.oam_addr;
        if self.oam_copy_done {
            // Primary OAM keeps scanning Y bytes. The write-disable signal turns
            // the even dot into a read from the current secondary OAM address.
            self.oam_copybuffer = self.sec_oam[self.sec_oam_addr & 0x1F];
            self.oam_addr = self.oam_addr.wrapping_add(4) & 0xFC;
        } else if self.sec_oam_addr < 32 {
            self.sec_oam[self.sec_oam_addr] = self.oam_copybuffer;
            if self.sprite_in_range || in_range {
                self.sprite0_added |= dot == 66;
                self.oam_addr = self.oam_addr.wrapping_add(1);
                self.sec_oam_addr += 1;
                self.sprite_in_range = self.sec_oam_addr & 3 != 0;
                // At the X byte the comparator is active again. A miss clears
                // the primary byte index after incrementing the full address.
                if !self.sprite_in_range && !in_range {
                    self.oam_addr &= 0xFC;
                }
            } else {
                self.oam_addr = self.oam_addr.wrapping_add(4) & 0xFC;
            }
        } else {
            self.oam_copybuffer = self.sec_oam[self.sec_oam_addr & 0x1F];
            if in_range || self.overflow_bug_counter != 0 {
                self.next_sprite_flags |= SPRITE_OVERFLOW;
                self.oam_addr = self.oam_addr.wrapping_add(1);
                self.overflow_bug_counter = (self.overflow_bug_counter + 1) & 3;
                if self.overflow_bug_counter == 0 {
                    self.oam_copy_done = true;
                    self.oam_addr &= 0xFC;
                }
            } else {
                // With writes disabled the sprite and byte indices advance
                // independently (no carry from the low two bits).
                self.oam_addr = (self.oam_addr.wrapping_add(4) & 0xFC)
                    | (self.oam_addr.wrapping_add(1) & 3);
            }
        }
        self.oam_copy_done |= self.oam_addr < old_addr && old_addr >= 0xFC;
    }

    /// Dots 257-320 with rendering on: secondary OAM is read back eight dots per
    /// sprite (Y, tile, attributes, X) into the sprite slots, while the bus does two
    /// dummy nametable fetches and then the sprite's two pattern fetches.
    pub(super) fn sprite_fetch_dot(&mut self, cart: &mut dyn Mapper) {
        let dot = self.dot;
        self.oam_addr = 0;
        let i = ((dot - 257) / 8) as usize;
        let phase = (dot - 257) & 7;
        self.oam_copybuffer = self.sec_oam[self.sec_oam_addr & 31];
        if phase < 4 {
            self.sprite_bytes[phase as usize] = self.oam_copybuffer;
        }
        if matches!(phase, 0..=2 | 7) {
            // 32 denotes an address wrapped to zero with further increments inhibited.
            self.sec_oam_addr = (self.sec_oam_addr + 1).min(32);
        }
        if phase == 3 {
            self.slots[i].x = self.oam_copybuffer;
            self.slots[i].attr = self.sprite_bytes[2];
            self.slots[i].is_sprite0 = i == 0 && self.sprite0_added;
        }
        match phase {
            0..=3 => { self.render_bus(cart, self.nt_addr(), dot & 1 != 0); }
            _ => self.fetch_sprite_pattern(cart, i, phase >= 6),
        }
    }

    fn fetch_sprite_pattern(&mut self, cart: &mut dyn Mapper, i: usize, high: bool) {
        let tall = self.ctrl & CTRL_SPRITE_SIZE != 0;
        let line = self.scanline;
        let [y, tile, attr, _] = self.sprite_bytes;
        let height: u16 = if tall { 16 } else { 8 };
        let valid = ((line as u8) as u16).checked_sub(y as u16).is_some_and(|row| row < height);
        // Mask first: $2000 may switch sprite size between evaluation and this fetch.
        let mut row = ((line as i32 - y as i32).rem_euclid(256) as u16) & (height - 1);
        if valid && attr & ATTR_FLIP_V != 0 {
            row ^= height - 1;
        }
        let addr = if tall {
            let table = ((tile & 1) as u16) << 12;
            let mut t = (tile & 0xFE) as u16;
            let mut r = row;
            if r >= 8 {
                t += 1;
                r -= 8;
            }
            table | (t << 4) | r
        } else {
            let table = if self.ctrl & CTRL_SPRITE_TABLE != 0 { 0x1000 } else { 0 };
            table | ((tile as u16) << 4) | (row & 7)
        };
        let latch = self.dot & 1 != 0;
        let data = self.render_bus(cart, addr + if high { 8 } else { 0 }, latch);
        if latch {
            return;
        }
        let pixels = if !valid { 0 } else if attr & ATTR_FLIP_H != 0 { data.reverse_bits() } else { data };
        if high {
            self.slots[i].hi = pixels;
        } else {
            self.slots[i].lo = pixels;
        }
    }

    /// The dot-339 start signal arrives after two more dots. On a short
    /// pre-render line this lets pixel zero use the previous counter state.
    #[inline]
    pub(super) fn clock_sprite_counter_start(&mut self) {
        if self.start_sprite_counters != 0 {
            self.start_sprite_counters -= 1;
            if self.start_sprite_counters == 0 {
                for slot in &mut self.slots {
                    slot.counting = slot.x != 0;
                }
            }
        }
    }

    /// Advance the eight sprite slots by one pixel. Returns the first opaque
    /// sprite pixel as (colour 1-3, attributes, is sprite 0).
    pub(super) fn clock_sprites(&mut self) -> Option<(u8, u8, bool)> {
        // Fast path: with every pattern byte clear no slot can output a pixel
        // and shifting changes nothing; only the X counters advance.
        if self.slots.iter().all(|slot| slot.lo | slot.hi == 0) {
            for slot in &mut self.slots {
                let counting = slot.counting;
                slot.x = slot.x.saturating_sub(counting as u8);
                slot.counting = counting & (slot.x != 0);
            }
            return None;
        }
        let mut pixel = None;
        for slot in &mut self.slots {
            if slot.counting {
                slot.x = slot.x.saturating_sub(1);
                slot.counting = slot.x != 0;
            } else if self.rendering_enabled {
                let color = (slot.lo >> 7) | ((slot.hi >> 6) & 2);
                if color != 0 && pixel.is_none() {
                    pixel = Some((color, slot.attr, slot.is_sprite0));
                }
                slot.lo <<= 1;
                slot.hi <<= 1;
            }
        }
        pixel
    }
}
