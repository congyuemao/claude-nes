//! Runs of dots at once. When the console has nothing to ask the PPU for a
//! while, most of a frame is ordinary: rendering stays on, no register effect
//! is in flight, and the work repeats every eight dots (one background tile).
//! `run_span` does exactly what eight or more calls of `tick` would, including
//! the order of the cartridge accesses. When only a dot or two are due,
//! `run_dot` puts off what can wait. Everything else falls back to `tick`.

use nes_cart::Mapper;

use super::{
    Ppu, DOTS_PER_LINE, MASK_GREYSCALE, MASK_SHOW_BG, MASK_SHOW_BG_LEFT, MASK_SHOW_SPRITES, MASK_SHOW_SPRITES_LEFT,
    SPRITE_OVERFLOW, SPRITE_ZERO_HIT, WIDTH,
};

/// Bit 7-n of the index in byte n: a pattern byte's pixels, leftmost first.
static SPREAD: [u64; 256] = {
    let mut table = [0; 256];
    let mut byte = 0;
    while byte < 256 {
        let mut bit = 0;
        while bit < 8 {
            if byte & (0x80 >> bit) != 0 {
                table[byte] |= 1 << (8 * bit);
            }
            bit += 1;
        }
        byte += 1;
    }
    table
};

/// What the coming dots look like, as long as the CPU touches no register.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Pace {
    /// Anything may happen: `tick` decides.
    #[default]
    Unknown,
    /// Rendering is on and no delayed register effect is on its way.
    Rendering,
    /// The same for a line without rendering, in vertical blanking.
    Idle,
}

impl Ppu {
    pub(super) fn next_pace(&self) -> Pace {
        #[cfg(test)]
        if self.plain {
            return Pace::Unknown;
        }
        let settled = self.pending_v.is_none()
            && self.read_pipeline == 0
            && self.start_sprite_counters == 0
            && self.prev_rendering_enabled == self.rendering_enabled
            && self.rendering_enabled == self.render_bits();
        if !settled {
            Pace::Unknown
        } else if !self.is_render_line() && self.sprite_flags == self.next_sprite_flags {
            Pace::Idle
        } else if self.scanline < 240 && self.rendering_enabled && self.dot & 1 == 0 {
            // Not between a fetch's two dots: a $2007 read may just have moved
            // v, and `fetch_dot` relies on the address staying as it was.
            Pace::Rendering
        } else {
            Pace::Unknown
        }
    }

    /// Run as many dots as possible in one go, at least eight and at most up
    /// to `target`. Returns false if there is nothing to gain here.
    #[inline]
    pub(super) fn run_span(&mut self, target: i64, cart: &mut dyn Mapper) -> bool {
        if self.pace == Pace::Unknown || self.master_clock + 8 * self.divider > target {
            return false;
        }
        if self.pace == Pace::Idle {
            return self.skip_idle_line(target);
        }
        if self.dot & 7 != 0 {
            return false;
        }
        match self.dot {
            0..=248 => {
                self.fetch_tile(cart);
                self.dot += 8;
                self.finish_tile();
            }
            264..=312 => {
                // Slot 0's fetches overlap the scroll reload; `tick` does those.
                for _ in 0..8 {
                    self.master_clock += self.divider;
                    self.dot += 1;
                    self.sprite_fetch_dot(cart);
                }
            }
            320 | 328 => {
                self.fetch_tile(cart);
                self.dot += 8;
                self.increment_x();
                self.shift_in_tile();
            }
            _ => return false,
        }
        true
    }

    /// Run the next dot the quick way, or return false if it needs `tick`.
    ///
    /// A board that follows the PPU's bus must see every fetch at its proper
    /// time, but nobody sees the pixels until the CPU asks. So the fetches run
    /// now, and the drawing waits until the tile is complete.
    #[inline]
    pub(super) fn run_dot(&mut self, cart: &mut dyn Mapper) -> bool {
        match (self.pace, self.dot) {
            (Pace::Rendering, 0..=255) => {
                self.dot += 1;
                self.undrawn += 1;
                self.fetch_dot(cart);
                if self.dot & 7 == 0 {
                    self.finish_drawn_tile();
                }
            }
            (Pace::Rendering, 264..=319) => {
                self.dot += 1;
                self.sprite_fetch_dot(cart);
            }
            (Pace::Idle, 1..=339) => self.dot += 1,
            _ => return false,
        }
        true
    }

    /// The bus work of one dot of a background tile (see `load_tile`).
    #[inline]
    fn fetch_dot(&mut self, cart: &mut dyn Mapper) {
        if self.dot & 1 != 0 {
            self.bus_addr = match self.dot & 7 {
                1 => self.nt_addr(),
                3 => self.at_addr(),
                phase => self.bg_pattern_addr(phase == 7),
            };
            self.notify(cart, self.bus_addr);
            return;
        }
        self.bus_data = cart.ppu_read(self.bus_addr);
        match self.dot & 7 {
            2 => self.nt_byte = self.bus_data,
            4 => self.latch_attributes(self.bus_data),
            6 => self.tile_lo = self.bus_data,
            _ => self.tile_hi = self.bus_data,
        }
    }

    fn finish_drawn_tile(&mut self) {
        if self.undrawn == 8 {
            self.undrawn = 0;
            self.finish_tile();
        } else {
            self.draw_waiting_pixels();
            self.next_tile_address();
        }
    }

    /// Draw the pixels that are still waiting. Whoever looks at the PPU or
    /// changes its registers calls this first.
    pub(crate) fn draw_waiting_pixels(&mut self) {
        let end = self.dot;
        for dot in end - u32::from(std::mem::take(&mut self.undrawn))..end {
            self.dot = dot + 1;
            self.sprite_flags = self.next_sprite_flags;
            self.draw_pixel();
            self.sprite_eval_dot();
            self.clock_background();
            self.wrap_secondary_oam();
        }
    }

    /// The coarse X step after each tile's fetches, and the fine Y step after
    /// the line's last.
    #[inline]
    fn next_tile_address(&mut self) {
        self.increment_x();
        if self.dot == 256 {
            self.increment_y();
        }
    }

    #[inline]
    fn wrap_secondary_oam(&mut self) {
        if self.dot == 64 || self.dot == 256 {
            self.sec_oam_addr = 0;
        }
    }

    /// Nothing happens in vertical blanking between the first dots of a line.
    fn skip_idle_line(&mut self, target: i64) -> bool {
        let last = DOTS_PER_LINE - 1;
        if self.dot == 0 || self.dot >= last {
            return false;
        }
        let dots = ((target - self.master_clock) / self.divider).min(i64::from(last - self.dot));
        self.dot += dots as u32;
        self.master_clock += dots * self.divider;
        true
    }

    /// The four fetches of a background tile: nametable, attributes and both
    /// pattern planes, two dots each (see `load_tile`).
    fn fetch_tile(&mut self, cart: &mut dyn Mapper) {
        let nametable = self.nt_addr();
        self.nt_byte = self.fetch_two_dots(cart, nametable, 1);
        let attributes = self.at_addr();
        let data = self.fetch_two_dots(cart, attributes, 3);
        self.latch_attributes(data);
        let low = self.bg_pattern_addr(false);
        self.tile_lo = self.fetch_two_dots(cart, low, 5);
        let high = self.bg_pattern_addr(true);
        self.tile_hi = self.fetch_two_dots(cart, high, 7);
        self.master_clock += 8 * self.divider;
    }

    /// `render_bus` for an address, `dot` dots from now, and then its data,
    /// with no $2007 read in flight.
    #[inline]
    fn fetch_two_dots(&mut self, cart: &mut dyn Mapper, addr: u16, dot: i64) -> u8 {
        self.bus_addr = addr;
        if self.has_listener() {
            self.notify_at(cart, addr, self.master_clock + dot * self.divider);
        }
        self.bus_data = cart.ppu_read(addr);
        self.bus_data
    }

    /// Eight dots of `clock_background`: the shifters move on by a whole tile.
    #[inline]
    fn shift_in_tile(&mut self) {
        self.shift_lo = self.shift_lo << 8 | u16::from(self.tile_lo);
        self.shift_hi = self.shift_hi << 8 | u16::from(self.tile_hi);
        self.attr_shift_lo = 0u8.wrapping_sub(self.cur_palette >> 2 & 1);
        self.attr_shift_hi = 0u8.wrapping_sub(self.cur_palette >> 3);
        self.cur_palette = self.tile_palette;
    }

    /// Everything but the fetches of dots 8n-7 to 8n, where `dot` now is 8n.
    fn finish_tile(&mut self) {
        self.next_tile_address();
        self.dot -= 8;
        let mut colors = self.background_pixels();
        let hit = if self.slots.skip_eight() { self.next_sprite_flags } else { self.mix_sprites(&mut colors) };
        self.output_tile(colors);

        for _ in 0..7 {
            self.dot += 1;
            self.sprite_eval_dot();
        }
        // The status register lags one dot: it misses what the last dot adds.
        self.sprite_flags = (hit & SPRITE_ZERO_HIT) | (self.next_sprite_flags & SPRITE_OVERFLOW);
        self.dot += 1;
        self.sprite_eval_dot();
        self.shift_in_tile();
        self.wrap_secondary_oam();
    }

    /// Palette indices (0-15) of the next eight background pixels.
    #[inline]
    fn background_pixels(&self) -> [u8; 8] {
        let fine_x = u32::from(self.fine_x);
        let plane = |shifter: u16| SPREAD[usize::from((shifter << fine_x) >> 8)];
        // Eight dots shift in the current tile's palette behind the latched one.
        let attribute = |latched: u8, bit: u8| plane(u16::from_be_bytes([latched, 0u8.wrapping_sub(bit & 1)]));
        let mut pattern = plane(self.shift_lo) | plane(self.shift_hi) << 1;
        if self.mask & MASK_SHOW_BG == 0 || (self.dot == 0 && self.mask & MASK_SHOW_BG_LEFT == 0) {
            pattern = 0;
        }
        let palette = attribute(self.attr_shift_lo, self.cur_palette >> 2) << 2
            | attribute(self.attr_shift_hi, self.cur_palette >> 3) << 3;
        (pattern | palette).to_le_bytes()
    }

    /// Clock the sprite slots over eight pixels and lay them over the
    /// background. Returns the sprite flags as they were before the last one.
    fn mix_sprites(&mut self, colors: &mut [u8; 8]) -> u8 {
        let mut flags = 0;
        let shown = self.mask & MASK_SHOW_SPRITES != 0 && (self.dot != 0 || self.mask & MASK_SHOW_SPRITES_LEFT != 0);
        for (i, color) in colors.iter_mut().enumerate() {
            if i == 7 {
                flags = self.next_sprite_flags;
            }
            let Some(sprite) = self.slots.clock(true) else { continue };
            if shown {
                *color = self.prioritize(*color, sprite, self.dot + i as u32 + 1);
            }
        }
        flags
    }

    /// Send eight pixels through the two-dot output pipeline.
    fn output_tile(&mut self, colors: [u8; 8]) {
        let grey = if self.mask & MASK_GREYSCALE != 0 { 0x30 } else { 0x3F };
        let emphasis = self.emphasis_bits();
        let start = self.scanline as usize * WIDTH + self.dot as usize;
        let raw = colors.map(|c| self.palette[if c & 3 != 0 { usize::from(c) } else { 0 }] & 0x3F);
        for (i, value) in self.out_pipe.into_iter().flatten() {
            self.frame[i as usize] = u16::from(value & grey) | emphasis;
        }
        for (pixel, value) in self.frame[start..start + 6].iter_mut().zip(raw) {
            *pixel = u16::from(value & grey) | emphasis;
        }
        self.out_pipe = [Some((start as u32 + 6, raw[6])), Some((start as u32 + 7, raw[7]))];
    }
}
