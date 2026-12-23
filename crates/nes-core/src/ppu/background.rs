//! Scrolling (the v/t VRAM address counters) and the background tile fetch and shifters.
//!
//! v and t use the nesdev "PPU scrolling" layout: `yyy NN YYYYY XXXXX`
//! (fine Y, nametable, coarse Y, coarse X).

use nes_cart::Mapper;

use super::{Ppu, CTRL_BG_TABLE};

impl Ppu {
    // ================================================================== scrolling

    #[inline]
    pub(super) fn increment_x(&mut self) {
        if self.v & 0x001F == 31 {
            self.v &= !0x001F;
            self.v ^= 0x0400;
        } else {
            self.v += 1;
        }
    }

    #[inline]
    pub(super) fn increment_y(&mut self) {
        if self.v & 0x7000 != 0x7000 {
            self.v += 0x1000;
        } else {
            self.v &= !0x7000;
            let mut y = (self.v & 0x03E0) >> 5;
            if y == 29 {
                y = 0;
                self.v ^= 0x0800;
            } else if y == 31 {
                y = 0;
            } else {
                y += 1;
            }
            self.v = (self.v & !0x03E0) | (y << 5);
        }
    }

    /// hori(v) = hori(t): coarse X and the horizontal nametable bit (dot 257).
    #[inline]
    pub(super) fn copy_horizontal_scroll(&mut self) {
        self.v = (self.v & !0x041F) | (self.t & 0x041F);
    }

    /// vert(v) = vert(t): fine Y, coarse Y and the vertical nametable bit
    /// (pre-render line, dots 280-304).
    #[inline]
    pub(super) fn copy_vertical_scroll(&mut self) {
        self.v = (self.v & !0x7BE0) | (self.t & 0x7BE0);
    }

    #[inline]
    pub(super) fn nt_addr(&self) -> u16 {
        0x2000 | (self.v & 0x0FFF)
    }

    #[inline]
    pub(super) fn at_addr(&self) -> u16 {
        0x23C0 | (self.v & 0x0C00) | ((self.v >> 4) & 0x38) | ((self.v >> 2) & 0x07)
    }

    // ================================================================== tile fetch and shifters

    pub(super) fn clock_background(&mut self) {
        if self.rendering_enabled {
            self.shift_lo <<= 1;
            self.shift_hi = (self.shift_hi << 1) | 1;
            self.attr_shift_lo = (self.attr_shift_lo << 1) | ((self.cur_palette >> 2) & 1);
            self.attr_shift_hi = (self.attr_shift_hi << 1) | (self.cur_palette >> 3);
        }
        // The high-plane fetch schedules both coarse X increment and parallel
        // load. A late rendering enable can clock the shifters but miss the load.
        if self.prev_rendering_enabled && self.dot & 7 == 0 {
            self.shift_lo = (self.shift_lo & 0xFF00) | self.tile_lo as u16;
            self.shift_hi = (self.shift_hi & 0xFF00) | self.tile_hi as u16;
            self.cur_palette = self.tile_palette;
        }
    }

    /// One dot of the eight-dot nametable / attribute / pattern low / pattern high
    /// fetch cycle (dots 1-256 and 321-336).
    pub(super) fn load_tile(&mut self, cart: &mut dyn Mapper) {
        if !self.rendering_enabled {
            return;
        }
        let phase = (self.dot - 1) & 7;
        let addr = match phase {
            0..=1 => self.nt_addr(),
            2..=3 => self.at_addr(),
            _ => self.bg_pattern_addr(phase >= 6),
        };
        let data = self.render_bus(cart, addr, phase & 1 == 0);
        match phase {
            1 => self.nt_byte = data,
            3 => self.latch_attributes(data),
            5 => self.tile_lo = data,
            7 => self.tile_hi = data,
            _ => {}
        }
    }

    /// Pick the current tile's two palette bits out of an attribute byte.
    #[inline]
    pub(super) fn latch_attributes(&mut self, data: u8) {
        let shift = ((self.v >> 4) & 4) | (self.v & 2);
        self.tile_palette = ((data >> shift) & 3) << 2;
    }

    #[inline]
    pub(super) fn bg_pattern_addr(&self, high: bool) -> u16 {
        let table: u16 = if self.ctrl & CTRL_BG_TABLE != 0 { 0x1000 } else { 0 };
        table | ((self.nt_byte as u16) << 4) | ((high as u16) << 3) | ((self.v >> 12) & 7)
    }
}
