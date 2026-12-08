//! Ricoh 2C02 PPU, emulated one dot at a time.
//!
//! References: nesdev "PPU rendering", "PPU scrolling", "PPU sprite evaluation",
//! "PPU registers", "PPU frame timing", "Open bus behavior".

use nes_cart::Mapper;

use crate::nes::Region;

pub const WIDTH: usize = 256;
pub const HEIGHT: usize = 240;

/// Palette RAM contents at power-up (as measured on hardware by blargg).
const POWER_UP_PALETTE: [u8; 32] = [
    0x09, 0x01, 0x00, 0x01, 0x00, 0x02, 0x02, 0x0D, 0x08, 0x10, 0x08, 0x24, 0x00, 0x00, 0x04, 0x2C,
    0x09, 0x01, 0x34, 0x03, 0x00, 0x04, 0x00, 0x14, 0x08, 0x3A, 0x00, 0x02, 0x00, 0x20, 0x2C, 0x08,
];

#[derive(Clone, Copy, Default)]
struct SpriteSlot {
    x: u8,
    lo: u8,
    hi: u8,
    attr: u8,
    is_sprite0: bool,
}

pub struct Ppu {
    region: Region,
    pub master_clock: i64,
    divider: i64,

    // registers
    ctrl: u8,
    mask: u8,
    vblank: bool,
    sprite0_hit: bool,
    sprite_overflow: bool,
    v: u16,
    t: u16,
    fine_x: u8,
    w: bool,
    read_buffer: u8,
    pub oam: [u8; 256],
    oam_addr: u8,
    pub palette: [u8; 32],

    // open bus ("I/O latch") with per-bit decay
    io_latch: u8,
    io_refresh: [u64; 8],

    // timing
    pub scanline: u32,
    pub dot: u32,
    pub frame_count: u64,
    odd_frame: bool,
    vblank_line: u32,
    prerender_line: u32,
    prevent_vbl: bool,
    rendering_enabled: bool,
    prev_rendering_enabled: bool,
    pending_v: Option<(u8, u16)>,

    // background pipeline
    nt_byte: u8,
    tile_addr: u16,
    tile_palette: u8,
    tile_lo: u8,
    tile_hi: u8,
    cur_palette: u8,
    prev_palette: u8,
    shift_lo: u16,
    shift_hi: u16,

    // sprites
    sec_oam: [u8; 32],
    sec_count: usize,
    sec_has_sprite0: bool,
    // cycle-accurate sprite evaluation state
    oam_copybuffer: u8,
    sec_oam_addr: usize,
    sprite_in_range: bool,
    sprite0_added: bool,
    overflow_bug_counter: u8,
    oam_copy_done: bool,
    sprite_addr_h: u8,
    sprite_addr_l: u8,
    slots: [SpriteSlot; 8],
    slot_count: usize,
    line_has_sprite: [bool; 257],

    frame: Vec<u16>,
}

impl Ppu {
    pub fn new(region: Region) -> Ppu {
        let mut p = Ppu {
            region,
            master_clock: 0,
            divider: 4,
            ctrl: 0,
            mask: 0,
            vblank: false,
            sprite0_hit: false,
            sprite_overflow: false,
            v: 0,
            t: 0,
            fine_x: 0,
            w: false,
            read_buffer: 0,
            oam: [0; 256],
            oam_addr: 0,
            palette: POWER_UP_PALETTE,
            io_latch: 0,
            io_refresh: [0; 8],
            scanline: 0,
            dot: 0,
            frame_count: 0,
            odd_frame: false,
            vblank_line: 241,
            prerender_line: 261,
            prevent_vbl: false,
            rendering_enabled: false,
            prev_rendering_enabled: false,
            pending_v: None,
            nt_byte: 0,
            tile_addr: 0,
            tile_palette: 0,
            tile_lo: 0,
            tile_hi: 0,
            cur_palette: 0,
            prev_palette: 0,
            shift_lo: 0,
            shift_hi: 0,
            sec_oam: [0xFF; 32],
            sec_count: 0,
            sec_has_sprite0: false,
            oam_copybuffer: 0xFF,
            sec_oam_addr: 0,
            sprite_in_range: false,
            sprite0_added: false,
            overflow_bug_counter: 0,
            oam_copy_done: false,
            sprite_addr_h: 0,
            sprite_addr_l: 0,
            slots: [SpriteSlot::default(); 8],
            slot_count: 0,
            line_has_sprite: [false; 257],
            frame: vec![0; WIDTH * HEIGHT],
        };
        p.set_region(region);
        p.scanline = p.prerender_line;
        p.dot = 340;
        p
    }

    pub fn set_region(&mut self, region: Region) {
        self.region = region;
        match region {
            Region::Ntsc => {
                self.divider = 4;
                self.vblank_line = 241;
                self.prerender_line = 261;
            }
            Region::Pal => {
                self.divider = 5;
                self.vblank_line = 241;
                self.prerender_line = 311;
            }
            Region::Dendy => {
                self.divider = 5;
                self.vblank_line = 291;
                self.prerender_line = 311;
            }
        }
        if self.scanline > self.prerender_line {
            self.scanline = self.prerender_line;
        }
    }

    /// Reset button: $2000/$2001/$2005/$2006 latch and write toggle cleared.
    pub fn reset(&mut self) {
        self.ctrl = 0;
        self.mask = 0;
        self.w = false;
        self.t = 0;
        self.fine_x = 0;
        self.read_buffer = 0;
        self.odd_frame = false;
        self.rendering_enabled = false;
        self.prev_rendering_enabled = false;
    }

    /// (ctrl, mask, v, t) for debugging tools.
    pub fn debug_regs(&self) -> (u8, u8, u16, u16) {
        (self.ctrl, self.mask, self.v, self.t)
    }

    pub fn frame_buffer(&self) -> &[u16] {
        &self.frame
    }

    /// NMI output line (active when the vblank flag and NMI enable are both set).
    #[inline]
    pub fn nmi_output(&self) -> bool {
        self.vblank && (self.ctrl & 0x80) != 0
    }

    #[inline]
    fn render_bits(&self) -> bool {
        self.mask & 0x18 != 0
    }

    #[inline]
    fn is_render_line(&self) -> bool {
        self.scanline < 240 || self.scanline == self.prerender_line
    }

    /// Catch the PPU up to `target` master clocks.
    #[inline]
    pub fn run_until(&mut self, target: i64, cart: &mut dyn Mapper) {
        while self.master_clock + self.divider <= target {
            self.master_clock += self.divider;
            self.tick(cart);
        }
    }

    // ================================================================== memory

    #[inline]
    fn fetch(&mut self, cart: &mut dyn Mapper, addr: u16) -> u8 {
        let a = addr & 0x3FFF;
        cart.ppu_bus_address(a);
        cart.ppu_read(a)
    }

    #[inline]
    fn palette_index(addr: u16) -> usize {
        let mut a = (addr & 0x1F) as usize;
        if a >= 0x10 && a & 3 == 0 {
            a -= 0x10;
        }
        a
    }

    #[inline]
    fn read_palette(&self, addr: u16) -> u8 {
        let v = self.palette[Self::palette_index(addr)];
        if self.mask & 1 != 0 {
            v & 0x30
        } else {
            v & 0x3F
        }
    }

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

    fn decay_latch(&mut self) {
        // Bits decay roughly 600 ms after last being driven (~36 frames).
        for b in 0..8 {
            if self.io_latch & (1 << b) != 0 && self.frame_count.saturating_sub(self.io_refresh[b]) > 36 {
                self.io_latch &= !(1 << b);
            }
        }
    }

    // ================================================================== CPU interface

    pub fn read_register(&mut self, addr: u16, cart: &mut dyn Mapper) -> u8 {
        match addr & 7 {
            2 => {
                let status = (self.vblank as u8) << 7
                    | (self.sprite0_hit as u8) << 6
                    | (self.sprite_overflow as u8) << 5;
                let v = status | (self.io_latch & 0x1F);
                self.refresh_latch(v, 0xE0);
                self.w = false;
                self.vblank = false;
                if self.scanline == self.vblank_line && self.dot == 0 {
                    // Reading one PPU clock before the flag is set: it reads as clear and is
                    // never set for this frame (and no NMI).
                    self.prevent_vbl = true;
                }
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
                    let pal = self.read_palette(addr);
                    // The buffer is filled with the nametable byte "underneath" the palette.
                    self.read_buffer = self.fetch(cart, addr - 0x1000);
                    let v = (pal & 0x3F) | (self.io_latch & 0xC0);
                    self.refresh_latch(v, 0x3F);
                    v
                } else {
                    let v = self.read_buffer;
                    self.read_buffer = self.fetch(cart, addr);
                    self.refresh_latch(v, 0xFF);
                    v
                };
                self.increment_v_after_access(cart);
                v
            }
            _ => self.io_latch,
        }
    }

    pub fn peek_register(&self, addr: u16) -> u8 {
        match addr & 7 {
            2 => {
                (self.vblank as u8) << 7
                    | (self.sprite0_hit as u8) << 6
                    | (self.sprite_overflow as u8) << 5
                    | (self.io_latch & 0x1F)
            }
            4 => self.oam[self.oam_addr as usize],
            7 => self.read_buffer,
            _ => self.io_latch,
        }
    }

    fn read_oam_data(&mut self) -> u8 {
        if self.rendering_enabled && self.scanline < 240 {
            // During rendering $2004 returns the value on the sprite evaluation bus.
            if self.dot >= 257 && self.dot <= 320 {
                let step = ((self.dot - 257) % 8).min(3) as usize;
                self.sec_oam_addr = ((self.dot - 257) / 8) as usize * 4 + step;
                self.oam_copybuffer = self.sec_oam[self.sec_oam_addr & 0x1F];
            } else if self.dot >= 321 || self.dot == 0 {
                // Between sprite fetches and the next evaluation the bus shows OAM2[0].
                self.oam_copybuffer = self.sec_oam[0];
            }
            return self.oam_copybuffer;
        }
        self.oam[self.oam_addr as usize]
    }

    pub fn write_register(&mut self, addr: u16, value: u8, cart: &mut dyn Mapper) {
        self.refresh_latch(value, 0xFF);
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
                let addr = self.v & 0x3FFF;
                if addr >= 0x3F00 {
                    self.palette[Self::palette_index(addr)] = value & 0x3F;
                    cart.ppu_bus_address(addr);
                } else {
                    cart.ppu_bus_address(addr);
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
            let inc = if self.ctrl & 0x04 != 0 { 32 } else { 1 };
            self.v = (self.v + inc) & 0x7FFF;
            cart.ppu_bus_address(self.v & 0x3FFF);
        }
    }

    // ================================================================== scrolling

    #[inline]
    fn increment_x(&mut self) {
        if self.v & 0x001F == 31 {
            self.v &= !0x001F;
            self.v ^= 0x0400;
        } else {
            self.v += 1;
        }
    }

    #[inline]
    fn increment_y(&mut self) {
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

    #[inline]
    fn nt_addr(&self) -> u16 {
        0x2000 | (self.v & 0x0FFF)
    }

    #[inline]
    fn at_addr(&self) -> u16 {
        0x23C0 | (self.v & 0x0C00) | ((self.v >> 4) & 0x38) | ((self.v >> 2) & 0x07)
    }

    // ================================================================== per-dot logic

    fn tick(&mut self, cart: &mut dyn Mapper) {
        // Delayed $2006 -> v update.
        if let Some((n, val)) = self.pending_v {
            if n <= 1 {
                self.pending_v = None;
                self.v = val;
                if !(self.rendering_enabled && self.is_render_line()) {
                    cart.ppu_bus_address(self.v & 0x3FFF);
                }
            } else {
                self.pending_v = Some((n - 1, val));
            }
        }

        // Advance position.
        self.dot += 1;
        if self.dot > 340 {
            self.dot = 0;
            self.scanline += 1;
            if self.scanline > self.prerender_line {
                self.scanline = 0;
                self.odd_frame = !self.odd_frame;
            }
        }

        let line = self.scanline;
        if line < 240 || line == self.prerender_line {
            if self.dot != 0 {
                self.render_dot(cart);
            }
        } else if line == self.vblank_line && self.dot == 1 {
            if !self.prevent_vbl {
                self.vblank = true;
            }
            self.prevent_vbl = false;
            self.frame_count += 1;
            self.decay_latch();
        }

        // Rendering enable takes effect with a one-dot delay.
        self.prev_rendering_enabled = self.rendering_enabled;
        self.rendering_enabled = self.render_bits();
    }

    fn render_dot(&mut self, cart: &mut dyn Mapper) {
        let dot = self.dot;
        let pre = self.scanline == self.prerender_line;
        let rendering = self.rendering_enabled;

        if dot <= 256 {
            self.load_tile(cart);
            if self.prev_rendering_enabled && dot & 7 == 0 {
                self.increment_x();
                if dot == 256 {
                    self.increment_y();
                }
            }
            if !pre {
                self.draw_pixel();
                if self.rendering_enabled {
                    // Shifters clock only while rendering; a 1 is shifted in at bit 0.
                    self.shift_lo = (self.shift_lo << 1) | 1;
                    self.shift_hi = (self.shift_hi << 1) | 1;
                }
                if rendering {
                    self.sprite_eval_dot();
                }
            } else if dot == 1 {
                self.vblank = false;
                self.sprite0_hit = false;
                self.sprite_overflow = false;
            }
            if pre && dot < 9 && rendering && self.oam_addr >= 8 {
                // OAMADDR >= 8 at the start of rendering copies 8 bytes to the start of OAM.
                let src = ((self.oam_addr & 0xF8) as usize) + (dot as usize - 1);
                self.oam[dot as usize - 1] = self.oam[src];
            }
        } else if dot <= 320 {
            if dot == 257 {
                if self.prev_rendering_enabled {
                    self.v = (self.v & !0x041F) | (self.t & 0x041F);
                }
                self.prepare_sprite_slots();
            }
            if rendering {
                self.oam_addr = 0;
                let i = ((dot - 257) / 8) as usize;
                match (dot - 257) % 8 {
                    0 => {
                        let a = self.nt_addr();
                        self.fetch(cart, a);
                    }
                    2 => {
                        let a = self.at_addr();
                        self.fetch(cart, a);
                    }
                    4 => self.fetch_sprite_pattern(cart, i, false),
                    6 => self.fetch_sprite_pattern(cart, i, true),
                    _ => {}
                }
                if pre && (280..=304).contains(&dot) {
                    self.v = (self.v & !0x7BE0) | (self.t & 0x7BE0);
                }
            }
        } else if dot <= 336 {
            self.load_tile(cart);
            if self.prev_rendering_enabled && (dot == 328 || dot == 336) {
                self.shift_lo = (self.shift_lo << 8) | 0xFF;
                self.shift_hi = (self.shift_hi << 8) | 0xFF;
                self.increment_x();
            }
        } else if dot == 337 || dot == 339 {
            if rendering {
                let a = self.nt_addr();
                self.fetch(cart, a);
                if pre && dot == 339 && self.odd_frame && self.region == Region::Ntsc {
                    // Odd frames skip the last dot of the pre-render line.
                    self.dot = 340;
                }
            }
        }
    }

    fn load_tile(&mut self, cart: &mut dyn Mapper) {
        if !self.rendering_enabled {
            return;
        }
        match self.dot & 7 {
            1 => {
                self.prev_palette = self.cur_palette;
                self.cur_palette = self.tile_palette;
                self.shift_lo = (self.shift_lo & 0xFF00) | self.tile_lo as u16;
                self.shift_hi = (self.shift_hi & 0xFF00) | self.tile_hi as u16;
                let a = self.nt_addr();
                self.nt_byte = self.fetch(cart, a);
                let table = if self.ctrl & 0x10 != 0 { 0x1000 } else { 0 };
                self.tile_addr = table | ((self.nt_byte as u16) << 4) | ((self.v >> 12) & 7);
            }
            3 => {
                let a = self.at_addr();
                let at = self.fetch(cart, a);
                let shift = ((self.v >> 4) & 4) | (self.v & 2);
                self.tile_palette = ((at >> shift) & 3) << 2;
            }
            5 => {
                let a = self.tile_addr;
                self.tile_lo = self.fetch(cart, a);
            }
            7 => {
                let a = self.tile_addr + 8;
                self.tile_hi = self.fetch(cart, a);
            }
            _ => {}
        }
    }

    // ================================================================== pixels

    fn draw_pixel(&mut self) {
        let x = (self.dot - 1) as usize;
        let color_index = if self.rendering_enabled || (self.v & 0x3F00) != 0x3F00 {
            let c = self.pixel_color();
            let addr = if c & 3 != 0 { c as u16 } else { 0 };
            self.read_palette(0x3F00 | addr)
        } else {
            // Rendering off with v pointing into palette RAM: that color is displayed.
            self.read_palette(self.v)
        };
        let mut emphasis = (self.mask >> 5) as u16;
        if self.region != Region::Ntsc {
            // PAL/Dendy swap red and green emphasis.
            emphasis = (emphasis & 4) | ((emphasis & 1) << 1) | ((emphasis & 2) >> 1);
        }
        self.frame[self.scanline as usize * WIDTH + x] = color_index as u16 | (emphasis << 6);
    }

    fn pixel_color(&mut self) -> u8 {
        let dot = self.dot as usize;
        let show_bg = self.mask & 0x08 != 0;
        let show_sp = self.mask & 0x10 != 0;
        let bg_min = if self.mask & 0x02 != 0 { 0 } else { 8 };
        let sp_min = if self.mask & 0x04 != 0 { 0 } else { 8 };

        let mut bg = 0u8;
        let mut bg_raw = 0u8;
        if dot > bg_min {
            let fx = self.fine_x as u16;
            bg_raw = ((((self.shift_lo << fx) & 0x8000) >> 15) | (((self.shift_hi << fx) & 0x8000) >> 14)) as u8;
            if show_bg {
                bg = bg_raw;
            }
        }

        if self.line_has_sprite[dot] && dot > sp_min {
            for i in 0..self.slot_count {
                let s = self.slots[i];
                let shift = dot as i32 - s.x as i32 - 1;
                if !(0..8).contains(&shift) {
                    continue;
                }
                let color = if s.attr & 0x40 != 0 {
                    ((s.lo >> shift) & 1) | (((s.hi >> shift) & 1) << 1)
                } else {
                    ((s.lo << shift) & 0x80) >> 7 | ((s.hi << shift) & 0x80) >> 6
                };
                if color != 0 {
                    if s.is_sprite0 && bg_raw != 0 && dot != 256 && show_bg && show_sp && !self.sprite0_hit {
                        self.sprite0_hit = true;
                    }
                    if show_sp && (bg == 0 || s.attr & 0x20 == 0) {
                        return 0x10 | ((s.attr & 3) << 2) | color;
                    }
                    break;
                }
            }
        }

        let fx = self.fine_x as u32;
        let pal = if fx + ((self.dot - 1) & 7) < 8 { self.prev_palette } else { self.cur_palette };
        pal + bg
    }

    // ================================================================== sprites

    /// Secondary OAM clear (dots 1-64) and sprite evaluation (dots 65-256) for the next
    /// scanline, one dot at a time, including the hardware's overflow-check bug.
    /// Follows nesdev "PPU sprite evaluation" (and Mesen's proven implementation).
    fn sprite_eval_dot(&mut self) {
        let dot = self.dot;
        if dot < 65 {
            self.oam_copybuffer = 0xFF;
            self.sec_oam[((dot - 1) >> 1) as usize] = 0xFF;
            return;
        }
        if dot == 65 {
            self.sprite0_added = false;
            self.sprite_in_range = false;
            self.sec_oam_addr = 0;
            self.overflow_bug_counter = 0;
            self.oam_copy_done = false;
            self.sprite_addr_h = (self.oam_addr >> 2) & 0x3F;
            self.sprite_addr_l = self.oam_addr & 3;
        } else if dot == 256 {
            self.sec_has_sprite0 = self.sprite0_added;
            self.sec_count = self.sec_oam_addr >> 2;
        }
        if dot & 1 == 1 {
            self.oam_copybuffer = self.oam[self.oam_addr as usize];
            return;
        }
        let height: i32 = if self.ctrl & 0x20 != 0 { 16 } else { 8 };
        let line = self.scanline as i32;
        if self.oam_copy_done {
            self.sprite_addr_h = (self.sprite_addr_h + 1) & 0x3F;
            if self.sec_oam_addr >= 0x20 {
                self.oam_copybuffer = self.sec_oam[self.sec_oam_addr & 0x1F];
            }
        } else {
            let y = self.oam_copybuffer as i32;
            if !self.sprite_in_range && line >= y && line < y + height {
                self.sprite_in_range = true;
            }
            if self.sec_oam_addr < 0x20 {
                self.sec_oam[self.sec_oam_addr] = self.oam_copybuffer;
                if self.sprite_in_range {
                    self.sprite_addr_l += 1;
                    self.sec_oam_addr += 1;
                    // "Sprite zero" is whichever sprite is processed first (at dot 66),
                    // not necessarily OAM entry 0 (misaligned / non-zero OAMADDR).
                    if dot == 66 {
                        self.sprite0_added = true;
                    }
                    if self.sec_oam_addr & 3 == 0 {
                        self.sprite_in_range = false;
                        self.sprite_addr_l = 0;
                        self.sprite_addr_h = (self.sprite_addr_h + 1) & 0x3F;
                        if self.sprite_addr_h == 0 {
                            self.oam_copy_done = true;
                        }
                    }
                } else {
                    // Y out of range: OAMADDR += 4 then & $FC (re-aligns a misaligned OAMADDR).
                    self.sprite_addr_h = (self.sprite_addr_h + 1) & 0x3F;
                    self.sprite_addr_l = 0;
                    if self.sprite_addr_h == 0 {
                        self.oam_copy_done = true;
                    }
                }
            } else {
                // Secondary OAM full: writes become reads; look for a 9th sprite.
                self.oam_copybuffer = self.sec_oam[self.sec_oam_addr & 0x1F];
                if self.sprite_in_range {
                    self.sprite_overflow = true;
                    self.sprite_addr_l += 1;
                    if self.sprite_addr_l == 4 {
                        self.sprite_addr_h = (self.sprite_addr_h + 1) & 0x3F;
                        self.sprite_addr_l = 0;
                    }
                    if self.overflow_bug_counter == 0 {
                        self.overflow_bug_counter = 3;
                    } else {
                        self.overflow_bug_counter -= 1;
                        if self.overflow_bug_counter == 0 {
                            self.oam_copy_done = true;
                            self.sprite_addr_l = 0;
                        }
                    }
                } else {
                    // Hardware bug: both the sprite index and the byte index advance
                    // (no carry between them; matches blargg's sprite_overflow_tests).
                    self.sprite_addr_h = (self.sprite_addr_h + 1) & 0x3F;
                    self.sprite_addr_l = (self.sprite_addr_l + 1) & 3;
                    if self.sprite_addr_h == 0 {
                        self.oam_copy_done = true;
                    }
                }
            }
        }
        self.oam_addr = (self.sprite_addr_l & 3) | (self.sprite_addr_h << 2);
    }

    fn prepare_sprite_slots(&mut self) {
        self.line_has_sprite = [false; 257];
        self.slot_count = 0;
        // On the pre-render line no evaluation happened: the fetches below still use the
        // stale secondary OAM from the last visible line (this matters for A12-clocked
        // mapper IRQs), but nothing is loaded for display.
    }

    fn fetch_sprite_pattern(&mut self, cart: &mut dyn Mapper, i: usize, high: bool) {
        let tall = self.ctrl & 0x20 != 0;
        let line = self.scanline;
        let (y, tile, attr, x, valid) = if i < self.sec_count {
            let s = &self.sec_oam[i * 4..i * 4 + 4];
            (s[0], s[1], s[2], s[3], true)
        } else {
            (0xFF, 0xFF, 0xFF, 0xFF, false)
        };
        let height: u16 = if tall { 16 } else { 8 };
        // Mask first: $2000 may switch sprite size between evaluation and this fetch.
        let mut row = ((line as i32 - y as i32).rem_euclid(256) as u16) & (height - 1);
        if valid && attr & 0x80 != 0 {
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
            let table = if self.ctrl & 0x08 != 0 { 0x1000 } else { 0 };
            table | ((tile as u16) << 4) | (row & 7)
        };
        let data = self.fetch(cart, addr + if high { 8 } else { 0 });
        if !valid || self.scanline == self.prerender_line {
            return;
        }
        if !high {
            self.slots[i] = SpriteSlot { x, lo: data, hi: 0, attr, is_sprite0: i == 0 && self.sec_has_sprite0 };
        } else {
            self.slots[i].hi = data;
            self.slot_count = i + 1;
            let start = x as usize + 1;
            for d in start..(start + 8).min(257) {
                self.line_has_sprite[d] = true;
            }
        }
    }
}
