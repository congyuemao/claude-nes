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

const SPRITE_ZERO_HIT: u8 = 0x40;
const SPRITE_OVERFLOW: u8 = 0x20;

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Default)]
struct SpriteSlot {
    x: u8,
    counting: bool,
    lo: u8,
    hi: u8,
    attr: u8,
    is_sprite0: bool,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Ppu {
    region: Region,
    pub master_clock: i64,
    sync_target: i64,
    divider: i64,

    // registers
    ctrl: u8,
    mask: u8,
    vblank: bool,
    sprite_flags: u8,
    next_sprite_flags: u8,
    v: u16,
    t: u16,
    fine_x: u8,
    w: bool,
    read_buffer: u8,
    #[serde(with = "nes_cart::byte_array")]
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
    bus_addr: u16,
    bus_data: u8,
    read_pipeline: u8,
    finish_dummy_fetch: bool,
    tile_palette: u8,
    tile_lo: u8,
    tile_hi: u8,
    cur_palette: u8,
    attr_shift_lo: u8,
    attr_shift_hi: u8,
    shift_lo: u16,
    shift_hi: u16,

    // sprites
    sec_oam: [u8; 32],
    sprite_bytes: [u8; 4],
    // cycle-accurate sprite evaluation state
    oam_copybuffer: u8,
    sec_oam_addr: usize,
    sprite_in_range: bool,
    sprite0_added: bool,
    overflow_bug_counter: u8,
    oam_copy_done: bool,
    slots: [SpriteSlot; 8],
    start_sprite_counters: u8,

    frame: Vec<u16>,
    // Stored alongside the v3 state payload so the v2 PPU layout stays readable.
    #[serde(skip, default = "empty_line_phases")]
    pub(crate) line_phases: [u8; HEIGHT],
    // The previous frame's phases, for displays that blend both fields.
    #[serde(skip, default = "empty_line_phases")]
    pub(crate) previous_line_phases: [u8; HEIGHT],
    /// Pixel output pipeline: generated pixels (frame index, raw palette value) reach the
    /// video output two dots later, where greyscale and colour emphasis from $2001 apply
    /// (nesdev "PPU rendering": output lags pixel generation; nmi_sync demo alignment).
    out_pipe: [Option<(u32, u8)>; 2],
}

fn empty_line_phases() -> [u8; HEIGHT] {
    [0; HEIGHT]
}

impl Ppu {
    pub fn new(region: Region) -> Ppu {
        let mut p = Ppu {
            region,
            master_clock: 0,
            sync_target: 0,
            divider: 4,
            ctrl: 0,
            mask: 0,
            vblank: false,
            sprite_flags: 0,
            next_sprite_flags: 0,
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
            bus_addr: 0,
            bus_data: 0,
            read_pipeline: 0,
            finish_dummy_fetch: false,
            tile_palette: 0,
            tile_lo: 0,
            tile_hi: 0,
            cur_palette: 0,
            attr_shift_lo: 0,
            attr_shift_hi: 0,
            shift_lo: 0,
            shift_hi: 0,
            sec_oam: [0xFF; 32],
            sprite_bytes: [0xFF; 4],
            oam_copybuffer: 0xFF,
            sec_oam_addr: 0,
            sprite_in_range: false,
            sprite0_added: false,
            overflow_bug_counter: 0,
            oam_copy_done: false,
            slots: [SpriteSlot::default(); 8],
            start_sprite_counters: 0,
            frame: vec![0; WIDTH * HEIGHT],
            line_phases: empty_line_phases(),
            previous_line_phases: empty_line_phases(),
            out_pipe: [None; 2],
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
        self.read_pipeline = 0;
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
        let skipped_now = self.finish_dummy_fetch && self.scanline == self.prerender_line && self.dot == 340;
        let beam = i64::from(self.scanline) * 341 + i64::from(self.dot) - i64::from(skipped_now);
        let divider = if self.region == Region::Ntsc { 4 } else { 5 };
        let frame_start = self.master_clock / divider - beam;
        let previous_length = (i64::from(self.prerender_line) + 1) * 341
            - i64::from(self.region == Region::Ntsc && !self.odd_frame && self.rendering_enabled);
        for (y, phase) in self.line_phases.iter_mut().enumerate() {
            let start = if y > self.scanline as usize { frame_start - previous_length } else { frame_start };
            *phase = ((start + y as i64 * 341).rem_euclid(3) * 8 % 12) as u8;
        }
    }

    /// Horizontal beam position at the framebuffer output. Pixel x is visible at x + 1.
    pub(crate) fn output_dot(&self) -> i32 {
        self.dot as i32 - self.out_pipe.len() as i32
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
        self.sync_target = target;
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

    /// First dot: the external latch holds AD0-7. Second dot: memory drives
    /// those pins with data, while A8-13 still come directly from the PPU.
    fn render_bus(&mut self, cart: &mut dyn Mapper, addr: u16, latch: bool) -> u8 {
        if latch {
            if self.read_pipeline & 1 == 0 {
                self.bus_addr = addr;
                cart.ppu_bus_address(addr);
                return self.bus_data;
            }
            // Simultaneous ALE and /RD: the previous data is still on AD0-7
            // as the latch opens. Use that value for the digital bus model.
            self.bus_addr = (addr & 0x3F00) | self.bus_data as u16;
            cart.ppu_bus_address(self.bus_addr);
        } else {
            let address = (addr & 0x3F00) | (self.bus_addr & 0xFF);
            if address != self.bus_addr {
                self.bus_addr = address;
                cart.ppu_bus_address(address);
            }
        }
        self.bus_data = cart.ppu_read(self.bus_addr);
        if self.read_pipeline & 4 != 0 {
            // The CPU read sequencer can also open the latch during a render read.
            self.bus_addr = (self.bus_addr & 0x3F00) | self.bus_data as u16;
        }
        self.bus_data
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
                let v = (vblank as u8) << 7 | self.sprite_flags | (self.io_latch & 0x1F);
                self.refresh_latch(v, 0xE0);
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
                let _ = cart;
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
                (self.vblank as u8) << 7 | self.sprite_flags | (self.io_latch & 0x1F)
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
                // Outside rendering, a $2007 read still in flight completes (buffer fill
                // and v increment) before a following write takes effect (blargg
                // read_write_2007: "read of $2007 just before write behaves normally").
                if self.read_pipeline != 0 && !(self.rendering_enabled && self.is_render_line()) {
                    self.bus_addr = self.v & 0x3FFF;
                    cart.ppu_bus_address(self.bus_addr);
                    let a = self.bus_addr;
                    self.read_buffer = self.fetch(cart, if a >= 0x3F00 { a - 0x1000 } else { a });
                    self.increment_v_after_access(cart);
                    self.read_pipeline = 0;
                }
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
        // The pixel and evaluation results reach the status latch on the next dot.
        self.sprite_flags = self.next_sprite_flags;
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
                self.previous_line_phases = self.line_phases;
            }
            if self.scanline < HEIGHT as u32 {
                // Pixel zero reaches the output at dot 3, exactly two carrier
                // cycles after dot 0. The clock counts only executed dots,
                // including the shorter odd pre-render line when enabled.
                self.line_phases[self.scanline as usize] =
                    ((self.master_clock / self.divider) % 3 * 8 % 12) as u8;
            }
        }

        let line = self.scanline;
        if line < 240 || line == self.prerender_line {
            let starts_rendering = !self.prev_rendering_enabled || (line == self.prerender_line && self.dot == 0);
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
            if self.dot != 0 {
                self.render_dot(cart);
            } else if self.finish_dummy_fetch {
                self.render_bus(cart, self.nt_addr(), false);
                self.finish_dummy_fetch = false;
            } else if self.rendering_enabled && self.read_pipeline & 1 != 0 {
                self.render_bus(cart, self.bg_pattern_addr(false), true);
            }
        } else if line == self.vblank_line && self.dot == 1 {
            if !self.prevent_vbl {
                self.vblank = true;
            }
            self.prevent_vbl = false;
            self.frame_count += 1;
            self.decay_latch();
        }

        if self.read_pipeline != 0 {
            let active = self.rendering_enabled && self.is_render_line();
            if !active && self.read_pipeline & 4 != 0 {
                self.bus_addr = self.v & 0x3FFF;
                cart.ppu_bus_address(self.bus_addr);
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

        // The dot-339 start signal arrives after two more dots. On a short
        // pre-render line this lets pixel zero use the previous counter state.
        if self.start_sprite_counters != 0 {
            self.start_sprite_counters -= 1;
            if self.start_sprite_counters == 0 {
                for slot in &mut self.slots {
                    slot.counting = slot.x != 0;
                }
            }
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
                if rendering {
                    self.sprite_eval_dot();
                }
            } else if dot == 65 && rendering {
                self.sprite0_added = false;
            } else if dot == 1 {
                self.vblank = false;
                self.sprite_flags = 0;
                self.next_sprite_flags = 0;
            }
            self.clock_background();
            if self.prev_rendering_enabled && (dot == 64 || dot == 256) {
                self.sec_oam_addr = 0;
            }
        } else if dot <= 320 {
            if dot <= 258 && !pre {
                // Drain the output pipeline (pixels 254 and 255).
                self.shift_output(None);
            }
            if rendering {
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
                if pre && (280..=304).contains(&dot) {
                    self.v = (self.v & !0x7BE0) | (self.t & 0x7BE0);
                }
            }
            if dot == 257 && self.prev_rendering_enabled {
                // The dummy fetch has already latched the old low address.
                self.v = (self.v & !0x041F) | (self.t & 0x041F);
            }
        } else if dot <= 336 {
            self.load_tile(cart);
            self.clock_background();
            if self.prev_rendering_enabled && (dot == 328 || dot == 336) {
                self.increment_x();
            }
        } else if rendering {
            self.render_bus(cart, self.nt_addr(), dot & 1 != 0);
            if dot == 339 {
                self.sec_oam_addr = 0;
                self.start_sprite_counters = 3;
                if pre && self.odd_frame && self.region == Region::Ntsc {
                    self.finish_dummy_fetch = true;
                    self.dot = 340;
                }
            }
        }
    }

    fn clock_background(&mut self) {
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

    fn load_tile(&mut self, cart: &mut dyn Mapper) {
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
            3 => {
                let shift = ((self.v >> 4) & 4) | (self.v & 2);
                self.tile_palette = ((data >> shift) & 3) << 2;
            }
            5 => self.tile_lo = data,
            7 => self.tile_hi = data,
            _ => {}
        }
    }

    fn bg_pattern_addr(&self, high: bool) -> u16 {
        let table = ((self.ctrl as u16 & 0x10) << 8) | ((self.nt_byte as u16) << 4);
        table | ((high as u16) << 3) | ((self.v >> 12) & 7)
    }

    // ================================================================== pixels

    fn draw_pixel(&mut self) {
        let x = (self.dot - 1) as usize;
        let sprite = self.clock_sprites();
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
    fn shift_output(&mut self, incoming: Option<(u32, u8)>) {
        let leaving = self.out_pipe[0];
        self.out_pipe[0] = self.out_pipe[1];
        self.out_pipe[1] = incoming;
        if let Some((i, raw)) = leaving {
            let c = if self.mask & 1 != 0 { raw & 0x30 } else { raw };
            let mut emphasis = (self.mask >> 5) as u16;
            if self.region != Region::Ntsc {
                // PAL/Dendy swap red and green emphasis.
                emphasis = (emphasis & 4) | ((emphasis & 1) << 1) | ((emphasis & 2) >> 1);
            }
            self.frame[i as usize] = c as u16 | (emphasis << 6);
        }
    }

    fn clock_sprites(&mut self) -> Option<(u8, u8, bool)> {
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

    fn pixel_color(&mut self, sprite: Option<(u8, u8, bool)>) -> u8 {
        let dot = self.dot as usize;
        let show_bg = self.mask & 0x08 != 0;
        let show_sp = self.mask & 0x10 != 0;
        let bg_min = if self.mask & 0x02 != 0 { 0 } else { 8 };
        let sp_min = if self.mask & 0x04 != 0 { 0 } else { 8 };

        let mut bg = 0u8;
        if show_bg && dot > bg_min {
            let fx = self.fine_x as u16;
            bg = ((((self.shift_lo << fx) & 0x8000) >> 15) | (((self.shift_hi << fx) & 0x8000) >> 14)) as u8;
        }

        if let Some((color, attr, is_sprite0)) = sprite {
            if show_sp && dot > sp_min {
                if is_sprite0 && bg != 0 && dot != 256 {
                    self.next_sprite_flags |= SPRITE_ZERO_HIT;
                }
                if bg == 0 || attr & 0x20 == 0 {
                    return 0x10 | ((attr & 3) << 2) | color;
                }
            }
        }

        let bit = 7 - self.fine_x;
        let palette = ((self.attr_shift_lo >> bit) & 1) | (((self.attr_shift_hi >> bit) & 1) << 1);
        (palette << 2) | bg
    }

    // ================================================================== sprites

    /// Secondary OAM clear (dots 1-64) and sprite evaluation (dots 65-256) for the next
    /// scanline, one dot at a time, including the hardware's overflow-check bug.
    /// Follows nesdev "PPU sprite evaluation" (and Mesen's proven implementation).
    fn sprite_eval_dot(&mut self) {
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
        let height: i32 = if self.ctrl & 0x20 != 0 { 16 } else { 8 };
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

    fn fetch_sprite_pattern(&mut self, cart: &mut dyn Mapper, i: usize, high: bool) {
        let tall = self.ctrl & 0x20 != 0;
        let line = self.scanline;
        let [y, tile, attr, _] = self.sprite_bytes;
        let height: u16 = if tall { 16 } else { 8 };
        let valid = ((line as u8) as u16).checked_sub(y as u16).is_some_and(|row| row < height);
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
        let latch = self.dot & 1 != 0;
        let data = self.render_bus(cart, addr + if high { 8 } else { 0 }, latch);
        if latch {
            return;
        }
        let pixels = if !valid { 0 } else if attr & 0x40 != 0 { data.reverse_bits() } else { data };
        if high {
            self.slots[i].hi = pixels;
        } else {
            self.slots[i].lo = pixels;
        }
    }
}
