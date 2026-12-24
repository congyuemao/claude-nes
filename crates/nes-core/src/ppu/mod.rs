//! Ricoh 2C02 PPU, emulated one dot at a time.
//!
//! References: nesdev "PPU rendering", "PPU scrolling", "PPU sprite evaluation",
//! "PPU registers", "PPU frame timing", "Open bus behavior".
//!
//! This file holds the state (serialized as-is into save states), the clock and the
//! per-dot scheduler. The work done on each dot lives in the submodules:
//! - `bus`: the PPU address/data bus as rendering and $2007 see it, palette RAM
//! - `registers`: the CPU side ($2000-$2007), the $2007 read sequencer, open bus
//! - `background`: the scroll counters (v/t) and background tile fetch and shifters
//! - `sprites`: sprite evaluation, sprite pattern fetch and the eight sprite slots
//! - `slots`: the eight sprite output units
//! - `output`: pixel priority, the two-dot output pipeline and NTSC line phases
//! - `spans`: whole tiles and idle lines at once, when nothing can interfere

use nes_cart::Mapper;

use crate::nes::Region;

use crate::rgb;
use bus::Listener;
use slots::SpriteSlots;
use spans::Pace;

mod background;
mod bus;
mod output;
mod registers;
mod slots;
mod spans;
mod sprites;
#[cfg(test)]
mod tests;

pub const WIDTH: usize = 256;
pub const HEIGHT: usize = 240;

/// Dots (PPU clocks) per scanline, numbered 0-340. The NTSC pre-render line
/// skips its last dot on odd frames while rendering is enabled.
pub(crate) const DOTS_PER_LINE: u32 = 341;

/// Palette RAM contents at power-up (as measured on hardware by blargg).
const POWER_UP_PALETTE: [u8; 32] = [
    0x09, 0x01, 0x00, 0x01, 0x00, 0x02, 0x02, 0x0D, 0x08, 0x10, 0x08, 0x24, 0x00, 0x00, 0x04, 0x2C,
    0x09, 0x01, 0x34, 0x03, 0x00, 0x04, 0x00, 0x14, 0x08, 0x3A, 0x00, 0x02, 0x00, 0x20, 0x2C, 0x08,
];

// PPUCTRL ($2000) bits. Bits 0-1 (base nametable) go straight into t.
/// VRAM address increment per $2007 access: 32 (down) instead of 1 (across).
const CTRL_INCREMENT_32: u8 = 0x04;
/// 8x8 sprite pattern table at $1000 instead of $0000 (ignored for 8x16 sprites).
const CTRL_SPRITE_TABLE: u8 = 0x08;
/// Background pattern table at $1000 instead of $0000.
const CTRL_BG_TABLE: u8 = 0x10;
/// 8x16 sprites instead of 8x8.
const CTRL_SPRITE_SIZE: u8 = 0x20;
/// Generate an NMI at the start of vblank.
const CTRL_NMI_ENABLE: u8 = 0x80;

// PPUMASK ($2001) bits.
const MASK_GREYSCALE: u8 = 0x01;
/// Show the background in the leftmost 8 pixels.
const MASK_SHOW_BG_LEFT: u8 = 0x02;
/// Show sprites in the leftmost 8 pixels.
const MASK_SHOW_SPRITES_LEFT: u8 = 0x04;
const MASK_SHOW_BG: u8 = 0x08;
const MASK_SHOW_SPRITES: u8 = 0x10;
/// Either layer enabled: the PPU fetches tiles and evaluates sprites ("rendering on").
const MASK_RENDERING: u8 = MASK_SHOW_BG | MASK_SHOW_SPRITES;
/// Colour emphasis, bits 5-7 (red, green, blue on NTSC; red and green swap on PAL/Dendy).
const MASK_EMPHASIS: u8 = 0xE0;

// PPUSTATUS ($2002) bits. Bit 7 (vblank) is kept as a separate flag.
const SPRITE_ZERO_HIT: u8 = 0x40;
const SPRITE_OVERFLOW: u8 = 0x20;

// Sprite attribute bits (OAM byte 2). Bits 0-1 select the sprite palette.
/// Sprite pixel is drawn behind opaque background pixels.
const ATTR_BEHIND_BG: u8 = 0x20;
const ATTR_FLIP_H: u8 = 0x40;
const ATTR_FLIP_V: u8 = 0x80;

// Save states serialize this struct with bincode: field order and types are the
// on-disk format. Do not reorder, add or retype fields without a state version bump.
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
    slots: SpriteSlots,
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

    /// Fixed by the console, not part of its state.
    #[serde(skip)]
    pub(crate) model: Model,
    /// What the cartridge hears of the address bus.
    #[serde(skip)]
    listener: Listener,
    /// How the next dots may run (see `spans`).
    #[serde(skip)]
    pace: Pace,
    /// Dots up to `dot` whose bus work is done and whose pixels are not.
    #[serde(skip)]
    undrawn: u8,
    /// Take no shortcuts, to have something to compare them with.
    #[cfg(test)]
    #[serde(skip)]
    pub(crate) plain: bool,
}

fn empty_line_phases() -> [u8; HEIGHT] {
    [0; HEIGHT]
}

/// What sets the RGB PPUs of arcade cabinets apart from the 2C02.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub(crate) struct Model {
    /// Added to every pixel of the frame buffer: the palette's number above
    /// the nine bits of the colour. 0 is the composite 2C02.
    palette: u16,
    /// `$2000` and `$2001` have changed places.
    swapped: bool,
    /// Bits of `$2002` with a fixed value.
    id_mask: u8,
    id: u8,
}

impl Model {
    pub(crate) fn rgb(palette: u16, swapped: bool, (id_mask, id): (u8, u8)) -> Model {
        Model { palette: palette << rgb::SHIFT, swapped, id_mask, id }
    }
}

/// Master clocks per dot, the line vertical blanking starts on, and the
/// pre-render line, which is the last.
fn frame_layout(region: Region) -> (i64, u32, u32) {
    match region {
        Region::Ntsc => (4, 241, 261),
        Region::Pal => (5, 241, 311),
        Region::Dendy => (5, 291, 311),
    }
}

impl Ppu {
    /// Whether a loaded state is one the PPU could be in (see `MachineState::check`).
    pub(crate) fn check(&self, region: Region) -> Result<(), &'static str> {
        let layout = (self.divider, self.vblank_line, self.prerender_line);
        if self.region != region || layout != frame_layout(region) {
            return Err("TV system");
        }
        if self.scanline > self.prerender_line || self.dot >= DOTS_PER_LINE {
            return Err("beam position");
        }
        let addresses = [self.v, self.t, self.pending_v.map_or(0, |(_, v)| v)];
        if addresses.iter().any(|&a| a > 0x7FFF) || self.bus_addr > 0x3FFF || self.fine_x > 7 {
            return Err("scroll position");
        }
        if self.sec_oam_addr > 32 || self.start_sprite_counters > 3 {
            return Err("sprite evaluation");
        }
        let in_flight = self.out_pipe.iter().flatten();
        if in_flight.into_iter().any(|&(i, color)| i as usize >= WIDTH * HEIGHT || color > 0x3F)
            || self.frame.iter().any(|&pixel| pixel > 0x1FF && pixel & !0x1FF != self.model.palette)
        {
            return Err("picture");
        }
        Ok(())
    }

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
            slots: SpriteSlots::default(),
            start_sprite_counters: 0,
            frame: vec![0; WIDTH * HEIGHT],
            line_phases: empty_line_phases(),
            previous_line_phases: empty_line_phases(),
            out_pipe: [None; 2],
            model: Model::default(),
            listener: Listener::Everything,
            pace: Pace::default(),
            undrawn: 0,
            #[cfg(test)]
            plain: false,
        };
        p.set_region(region);
        p.scanline = p.prerender_line;
        p.dot = DOTS_PER_LINE - 1;
        p
    }

    pub fn set_region(&mut self, region: Region) {
        self.pace = Pace::Unknown;
        self.region = region;
        (self.divider, self.vblank_line, self.prerender_line) = frame_layout(region);
        if self.scanline > self.prerender_line {
            self.scanline = self.prerender_line;
        }
    }

    /// Put the palette's number on the whole picture: on the empty one of a
    /// new console, and on one from a state older than these numbers.
    pub(crate) fn label_picture(&mut self) {
        for pixel in &mut self.frame {
            *pixel = *pixel & 0x1FF | self.model.palette;
        }
    }

    /// Reset button: $2000/$2001/$2005/$2006 latch and write toggle cleared.
    pub fn reset(&mut self) {
        self.pace = Pace::Unknown;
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

    #[cfg(test)]
    pub(crate) fn frame_buffer_mut(&mut self) -> &mut [u16] {
        &mut self.frame
    }

    /// NMI output line (active when the vblank flag and NMI enable are both set).
    #[inline]
    pub fn nmi_output(&self) -> bool {
        self.vblank && (self.ctrl & CTRL_NMI_ENABLE) != 0
    }

    #[inline]
    fn render_bits(&self) -> bool {
        self.mask & MASK_RENDERING != 0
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
            if self.run_span(target, cart) {
                continue;
            }
            self.master_clock += self.divider;
            if !self.run_dot(cart) {
                self.tick(cart);
                self.pace = self.next_pace();
            }
        }
    }

    /// The earliest that A12 can clock an MMC3-style counter for the `n`th time
    /// from now. Before each clock the line is low for four CPU clocks, which
    /// takes at least ten dots.
    pub(crate) fn nth_a12_clock(&self, n: u32) -> i64 {
        self.master_clock + (10 * i64::from(n) - 9) * self.divider
    }

    /// The first `run_until` target at which the console could notice a change
    /// by itself, without asking the PPU: vertical blanking starting (NMI, end
    /// of the frame) or ending. May be a dot early, never late.
    pub(crate) fn next_event(&self) -> i64 {
        let here = i64::from(self.scanline * DOTS_PER_LINE + self.dot);
        let start = i64::from(self.vblank_line * DOTS_PER_LINE + 1);
        let end = i64::from(self.prerender_line * DOTS_PER_LINE + 1);
        let dots = if here < start {
            start - here
        } else if here < end {
            end - here
        } else {
            // The pre-render line may still lose its last dot.
            i64::from((self.prerender_line + 1) * DOTS_PER_LINE) - here + start - 1
        };
        self.master_clock + dots * self.divider
    }

    // ================================================================== per-dot logic

    fn tick(&mut self, cart: &mut dyn Mapper) {
        // The pixel and evaluation results reach the status latch on the next dot.
        self.sprite_flags = self.next_sprite_flags;
        // Delayed $2006 -> v update.
        self.apply_pending_v(cart);

        // Advance position.
        self.dot += 1;
        if self.dot >= DOTS_PER_LINE {
            self.dot = 0;
            self.scanline += 1;
            if self.scanline > self.prerender_line {
                self.scanline = 0;
                self.odd_frame = !self.odd_frame;
                self.previous_line_phases = self.line_phases;
            }
            self.record_line_phase();
        }

        if self.is_render_line() {
            self.copy_oam_row_on_render_start();
            if self.dot != 0 {
                self.render_dot(cart);
            } else if self.finish_dummy_fetch {
                self.render_bus(cart, self.nt_addr(), false);
                self.finish_dummy_fetch = false;
            } else if self.rendering_enabled && self.read_pipeline & 1 != 0 {
                self.render_bus(cart, self.bg_pattern_addr(false), true);
            }
        } else if self.scanline == self.vblank_line && self.dot == 1 {
            if !self.prevent_vbl {
                self.vblank = true;
            }
            self.prevent_vbl = false;
            self.frame_count += 1;
            self.decay_latch();
        }

        self.clock_read_pipeline(cart);
        self.clock_sprite_counter_start();

        // Rendering enable takes effect with a one-dot delay.
        self.prev_rendering_enabled = self.rendering_enabled;
        self.rendering_enabled = self.render_bits();
    }

    /// Dots 1-340 of a visible or pre-render line.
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
                self.sprite_fetch_dot(cart);
                if pre && (280..=304).contains(&dot) {
                    self.copy_vertical_scroll();
                }
            }
            if dot == 257 && self.prev_rendering_enabled {
                // The dummy fetch has already latched the old low address.
                self.copy_horizontal_scroll();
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
                // The RGB PPUs have no color carrier to alternate and keep the dot.
                if pre && self.odd_frame && self.region == Region::Ntsc && self.model.palette == 0 {
                    self.finish_dummy_fetch = true;
                    self.dot = DOTS_PER_LINE - 1;
                }
            }
        }
    }
}
