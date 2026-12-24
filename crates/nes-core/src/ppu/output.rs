//! Pixel output: background/sprite priority, the two-dot output pipeline into the
//! frame buffer (greyscale and colour emphasis), and the NTSC carrier phase of each line.

use crate::nes::Region;

use super::slots::SpritePixel;
use super::{
    Ppu, ATTR_BEHIND_BG, DOTS_PER_LINE, HEIGHT, MASK_EMPHASIS, MASK_GREYSCALE, MASK_SHOW_BG, MASK_SHOW_BG_LEFT,
    MASK_SHOW_SPRITES, MASK_SHOW_SPRITES_LEFT, SPRITE_ZERO_HIT, WIDTH,
};

impl Ppu {
    // ================================================================== NTSC line phases

    /// NTSC carrier phase at the first visible pixel of each framebuffer row.
    pub fn ntsc_line_phases(&self) -> &[u8; HEIGHT] {
        &self.line_phases
    }

    /// The carrier phases of the frame before this one. While rendering is
    /// on, the skipped odd-frame dot makes the phase alternate between two
    /// values every frame, so composite artifacts flip at 30 Hz.
    pub fn ntsc_previous_line_phases(&self) -> &[u8; HEIGHT] {
        &self.previous_line_phases
    }

    /// After loading a state the previous frame is unknown. Assume it was one
    /// full-length frame earlier (four carrier steps back on every line).
    pub(crate) fn guess_previous_line_phases(&mut self) {
        self.previous_line_phases = self.line_phases.map(|phase| (phase + 8) % 12);
    }

    pub(crate) fn recover_v2_line_phases(&mut self) {
        // V2 saved the beam and elapsed clocks. A complete picture can be
        // reconstructed exactly. During active scanout, the old format did
        // not record whether the preceding pre-render line lost its last dot.
        let line_dots = i64::from(DOTS_PER_LINE);
        let skipped_now = self.finish_dummy_fetch && self.scanline == self.prerender_line && self.dot == DOTS_PER_LINE - 1;
        let beam = i64::from(self.scanline) * line_dots + i64::from(self.dot) - i64::from(skipped_now);
        let divider = if self.region == Region::Ntsc { 4 } else { 5 };
        let frame_start = self.master_clock / divider - beam;
        let previous_length = (i64::from(self.prerender_line) + 1) * line_dots
            - i64::from(self.region == Region::Ntsc && !self.odd_frame && self.rendering_enabled);
        for (y, phase) in self.line_phases.iter_mut().enumerate() {
            let start = if y > self.scanline as usize { frame_start - previous_length } else { frame_start };
            *phase = ((start + y as i64 * line_dots).rem_euclid(3) * 8 % 12) as u8;
        }
    }

    /// Called at dot 0 of every line.
    #[inline]
    pub(super) fn record_line_phase(&mut self) {
        if self.scanline < HEIGHT as u32 {
            // Pixel zero reaches the output at dot 3, exactly two carrier
            // cycles after dot 0. The clock counts only executed dots,
            // including the shorter odd pre-render line when enabled.
            self.line_phases[self.scanline as usize] =
                ((self.master_clock / self.divider) % 3 * 8 % 12) as u8;
        }
    }

    // ================================================================== pixels

    /// Horizontal beam position at the framebuffer output. Pixel x is visible at x + 1.
    pub(crate) fn output_dot(&self) -> i32 {
        self.dot as i32 - self.out_pipe.len() as i32
    }

    pub(super) fn draw_pixel(&mut self) {
        let x = (self.dot - 1) as usize;
        let sprite = self.slots.clock(self.rendering_enabled);
        let raw = if self.rendering_enabled || (self.v & 0x3F00) != 0x3F00 {
            let c = self.pixel_color(sprite);
            let addr = if c & 3 != 0 { c as u16 } else { 0 };
            self.palette[Self::palette_index(0x3F00 | addr)] & 0x3F
        } else {
            // Rendering off with v pointing into palette RAM: that color is displayed.
            self.palette[Self::palette_index(self.v)] & 0x3F
        };
        self.shift_output(Some(((self.scanline as usize * WIDTH + x) as u32, raw)));
    }

    /// Advance the two-dot output pipeline; the pixel leaving it gets the current
    /// greyscale / emphasis bits.
    pub(super) fn shift_output(&mut self, incoming: Option<(u32, u8)>) {
        let leaving = self.out_pipe[0];
        self.out_pipe[0] = self.out_pipe[1];
        self.out_pipe[1] = incoming;
        if let Some((i, raw)) = leaving {
            let c = if self.mask & MASK_GREYSCALE != 0 { raw & 0x30 } else { raw };
            self.frame[i as usize] = c as u16 | self.emphasis_bits();
        }
    }

    /// The part of a frame buffer value that all pixels share: colour
    /// emphasis (bits 6-8) and the PPU's palette.
    #[inline]
    pub(super) fn emphasis_bits(&self) -> u16 {
        let mut emphasis = ((self.mask & MASK_EMPHASIS) >> 5) as u16;
        if self.region != Region::Ntsc {
            // PAL/Dendy swap red and green emphasis.
            emphasis = (emphasis & 4) | ((emphasis & 1) << 1) | ((emphasis & 2) >> 1);
        }
        emphasis << 6 | self.model.palette
    }

    /// Background/sprite priority and sprite 0 hit. Returns a palette RAM index
    /// (0-31); colour 0 of any palette shows the backdrop.
    fn pixel_color(&mut self, sprite: Option<SpritePixel>) -> u8 {
        let dot = self.dot;
        let show_bg = self.mask & MASK_SHOW_BG != 0;
        let show_sp = self.mask & MASK_SHOW_SPRITES != 0;
        let bg_min = if self.mask & MASK_SHOW_BG_LEFT != 0 { 0 } else { 8 };
        let sp_min = if self.mask & MASK_SHOW_SPRITES_LEFT != 0 { 0 } else { 8 };

        let mut bg = 0u8;
        if show_bg && dot > bg_min {
            let fx = self.fine_x as u16;
            bg = ((((self.shift_lo << fx) & 0x8000) >> 15) | (((self.shift_hi << fx) & 0x8000) >> 14)) as u8;
        }

        let bit = 7 - self.fine_x;
        let palette = ((self.attr_shift_lo >> bit) & 1) | (((self.attr_shift_hi >> bit) & 1) << 1);
        let background = (palette << 2) | bg;
        match sprite {
            Some(sprite) if show_sp && dot > sp_min => self.prioritize(background, sprite, dot),
            _ => background,
        }
    }

    /// A shown sprite pixel against the background's palette index: notes a
    /// sprite 0 hit and returns the index in front.
    #[inline]
    pub(super) fn prioritize(&mut self, background: u8, sprite: SpritePixel, dot: u32) -> u8 {
        let transparent = background & 3 == 0;
        if sprite.is_sprite0 && !transparent && dot != 256 {
            self.next_sprite_flags |= SPRITE_ZERO_HIT;
        }
        if transparent || sprite.attr & ATTR_BEHIND_BG == 0 {
            0x10 | ((sprite.attr & 3) << 2) | sprite.color
        } else {
            background
        }
    }
}
