//! The CPU side: $2000-$2007 reads and writes, the delayed effects of $2006 and
//! $2007 on the PPU clock, and the open-bus ("I/O latch") value with bit decay.

use nes_cart::Mapper;

use crate::nes::Region;

use super::spans::Pace;
use super::{Ppu, CTRL_INCREMENT_32};

impl Ppu {
    // ================================================================== open bus

    #[inline]
    fn refresh_latch(&mut self, value: u8, mask: u8) {
        self.io_latch = (self.io_latch & !mask) | (value & mask);
        for b in 0..8 {
            if mask & (1 << b) != 0 {
                self.io_refresh[b] = self.frame_count;
            }
        }
    }

    pub(super) fn decay_latch(&mut self) {
        // Bits decay roughly 600 ms after last being driven (~36 frames).
        for b in 0..8 {
            if self.io_latch & (1 << b) != 0 && self.frame_count.saturating_sub(self.io_refresh[b]) > 36 {
                self.io_latch &= !(1 << b);
            }
        }
    }

    // ================================================================== CPU interface

    pub fn read_register(&mut self, addr: u16, cart: &mut dyn Mapper) -> u8 {
        self.draw_waiting_pixels();
        self.pace = Pace::Unknown;
        match addr & 7 {
            2 => {
                let vblank = self.vblank;
                self.w = false;
                self.vblank = false;
                if self.scanline == self.vblank_line && self.dot == 0 {
                    // Reading one PPU clock before the flag is set: it reads as clear and is
                    // never set for this frame (and no NMI).
                    self.prevent_vbl = true;
                }
                // Vblank is latched on M2 rise, but the sprite flags drive the
                // bus until M2 falls. Finish this read phase before sampling them.
                self.run_until(self.read_end_clock(), cart);
                self.draw_waiting_pixels();
                let v = (vblank as u8) << 7 | self.sprite_flags | (self.io_latch & 0x1F);
                let v = v & !self.model.id_mask | self.model.id;
                self.refresh_latch(v, 0xE0 | self.model.id_mask);
                v
            }
            4 => {
                let v = self.read_oam_data();
                self.refresh_latch(v, 0xFF);
                v
            }
            7 => {
                let addr = self.v & 0x3FFF;
                let v = if addr >= 0x3F00 {
                    let v = self.read_palette(addr) | (self.io_latch & 0xC0);
                    self.refresh_latch(v, 0x3F);
                    v
                } else {
                    let v = self.read_buffer;
                    self.refresh_latch(v, 0xFF);
                    v
                };
                // After M2 falls, synchronize to the PPU clock. ALE and /RD follow two
                // dots apart (sharing the external bus with rendering when it is on).
                // The buffer therefore fills a few dots after the read, also in vblank:
                // a second read one CPU cycle later (e.g. LDA $20F7,X crossing a page)
                // still returns the old buffer (blargg double_2007_read).
                let to_edge = (self.read_end_clock() - self.master_clock + self.divider - 1) / self.divider;
                self.read_pipeline |= 1 << (to_edge + 2);
                v
            }
            _ => self.io_latch,
        }
    }

    fn read_end_clock(&self) -> i64 {
        self.sync_target + if self.region == Region::Ntsc { 7 } else { 9 }
    }

    pub fn peek_register(&self, addr: u16) -> u8 {
        match addr & 7 {
            2 => {
                let v = (self.vblank as u8) << 7 | self.sprite_flags | (self.io_latch & 0x1F);
                v & !self.model.id_mask | self.model.id
            }
            4 => self.oam[self.oam_addr as usize],
            7 => self.read_buffer,
            _ => self.io_latch,
        }
    }

    fn read_oam_data(&self) -> u8 {
        if self.rendering_enabled && self.is_render_line() {
            if self.dot >= 321 || self.dot == 0 {
                return self.sec_oam[self.sec_oam_addr & 31];
            }
            return self.oam_copybuffer;
        }
        self.oam[self.oam_addr as usize]
    }

    pub fn write_register(&mut self, addr: u16, value: u8, cart: &mut dyn Mapper) {
        self.draw_waiting_pixels();
        self.pace = Pace::Unknown;
        self.refresh_latch(value, 0xFF);
        let addr = if self.model.swapped && addr & 6 == 0 { addr ^ 1 } else { addr };
        match addr & 7 {
            0 => {
                self.ctrl = value;
                self.t = (self.t & !0x0C00) | (((value & 3) as u16) << 10);
            }
            1 => {
                self.mask = value;
            }
            3 => self.oam_addr = value,
            4 => {
                if self.render_bits() && self.is_render_line() {
                    // Writes during rendering don't modify OAM but bump the high 6 bits.
                    self.oam_addr = self.oam_addr.wrapping_add(4) & 0xFC;
                } else {
                    // Attribute bits 2-4 don't exist in OAM.
                    let v = if self.oam_addr & 3 == 2 { value & 0xE3 } else { value };
                    self.oam[self.oam_addr as usize] = v;
                    self.oam_addr = self.oam_addr.wrapping_add(1);
                }
            }
            5 => {
                if !self.w {
                    self.t = (self.t & !0x001F) | ((value >> 3) as u16);
                    self.fine_x = value & 7;
                } else {
                    self.t = (self.t & !0x73E0) | (((value & 0x07) as u16) << 12) | (((value & 0xF8) as u16) << 2);
                }
                self.w = !self.w;
            }
            6 => {
                if !self.w {
                    self.t = (self.t & 0x00FF) | (((value & 0x3F) as u16) << 8);
                } else {
                    self.t = (self.t & 0x7F00) | value as u16;
                    // v is updated a few dots after the second write.
                    self.pending_v = Some((3, self.t));
                }
                self.w = !self.w;
            }
            7 => {
                // Outside rendering, a $2007 read still in flight completes (buffer fill
                // and v increment) before a following write takes effect (blargg
                // read_write_2007: "read of $2007 just before write behaves normally").
                if self.read_pipeline != 0 && !(self.rendering_enabled && self.is_render_line()) {
                    self.bus_addr = self.v & 0x3FFF;
                    self.notify(cart, self.bus_addr);
                    let a = self.bus_addr;
                    self.read_buffer = self.fetch(cart, if a >= 0x3F00 { a - 0x1000 } else { a });
                    self.increment_v_after_access(cart);
                    self.read_pipeline = 0;
                }
                let addr = self.v & 0x3FFF;
                if addr >= 0x3F00 {
                    self.palette[Self::palette_index(addr)] = value & 0x3F;
                    self.notify(cart, addr);
                } else {
                    self.notify(cart, addr);
                    cart.ppu_write(addr, value);
                }
                self.increment_v_after_access(cart);
            }
            _ => {}
        }
    }

    fn increment_v_after_access(&mut self, cart: &mut dyn Mapper) {
        if self.rendering_enabled && self.is_render_line() {
            // $2007 access during rendering glitches both scroll increments.
            self.increment_x();
            self.increment_y();
        } else {
            let inc = if self.ctrl & CTRL_INCREMENT_32 != 0 { 32 } else { 1 };
            self.v = (self.v + inc) & 0x7FFF;
            self.notify(cart, self.v & 0x3FFF);
        }
    }

    // ================================================================== per-dot effects

    /// The second $2006 write reaches v a few dots later.
    #[inline]
    pub(super) fn apply_pending_v(&mut self, cart: &mut dyn Mapper) {
        if let Some((n, val)) = self.pending_v {
            if n <= 1 {
                self.pending_v = None;
                self.v = val;
                if !(self.rendering_enabled && self.is_render_line()) {
                    self.notify(cart, self.v & 0x3FFF);
                }
            } else {
                self.pending_v = Some((n - 1, val));
            }
        }
    }

    /// The $2007 read sequencer, shifted once per dot: bit 2 of `read_pipeline`
    /// puts v on the bus (ALE), bit 0 fills the read buffer (/RD) and increments v.
    #[inline]
    pub(super) fn clock_read_pipeline(&mut self, cart: &mut dyn Mapper) {
        if self.read_pipeline != 0 {
            let active = self.rendering_enabled && self.is_render_line();
            if !active && self.read_pipeline & 4 != 0 {
                self.bus_addr = self.v & 0x3FFF;
                self.notify(cart, self.bus_addr);
            }
            if self.read_pipeline & 1 != 0 {
                self.read_buffer = if active {
                    self.bus_data
                } else {
                    let addr = (self.v & 0x3F00) | (self.bus_addr & 0xFF);
                    self.fetch(cart, if addr >= 0x3F00 { addr - 0x1000 } else { addr })
                };
                self.increment_v_after_access(cart);
            }
            self.read_pipeline >>= 1;
        }
    }
}
