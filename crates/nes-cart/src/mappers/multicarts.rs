//! Discrete multicarts. Bank numbers inside the address decoders are 16 KiB
//! PRG pages and 8 KiB CHR pages unless the helper explicitly specifies a size.
use super::hv_mirroring;
use crate::{CartBase, Mapper, Mirroring, NtSource, RomInfo};

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Multicart {
    base: CartBase,
    regs: [u8; 2],
    scratch: [u8; 4],
    addr: u16,
    reset_bank: u8,
    open_prg: bool,
    chr_locked: bool,
    pad_mask: u16,
}
impl Multicart {
    pub fn new(i: &RomInfo) -> Self {
        let mut base = CartBase::new(i);
        base.prg_ram_enabled = i.mapper == 241
            || ((i.battery || i.nes2 || i.trainer.is_some()) && matches!(i.mapper, 15 | 227 | 242));
        if i.mapper == 241 && base.prg_ram.is_empty() {
            base.prg_ram.resize(8192, 0);
        }
        let mut m = Self {
            base,
            regs: [0; 2],
            scratch: [0; 4],
            addr: 0,
            reset_bank: 0,
            open_prg: false,
            chr_locked: false,
            pad_mask: 0,
        };
        m.reset(false);
        m
    }
    fn halves(&mut self, lo: u16, hi: u16) {
        self.base.set_prg_16k(0, lo as isize);
        self.base.set_prg_16k(1, hi as isize);
    }
    fn nrom(&mut self, bank: u16, small: bool) {
        if small {
            self.halves(bank, bank);
        } else {
            self.base.set_prg_32k((bank >> 1) as isize);
        }
    }
    fn mirror(&mut self, horizontal: bool) {
        self.base.set_mirroring(hv_mirroring(u8::from(horizontal)));
    }
    fn chr(&mut self, bank: u16) {
        self.base.set_chr_8k(bank as isize);
    }
    fn contra(&mut self, addr: u16, v: u8) {
        let bank = u16::from(v & 63);
        self.mirror(v & 64 != 0);
        self.chr_locked = matches!(addr & 3, 0 | 3);
        match addr & 3 {
            0 => self.nrom(bank, false),
            1 => self.halves(bank, bank | 7),
            2 => {
                for i in 0..4 {
                    self.base
                        .set_prg_8k(i, (bank * 2 + u16::from(v >> 7)) as isize);
                }
            }
            _ => self.nrom(bank, true),
        }
    }
    fn caltron(&mut self, a: u16, v: u8) {
        if (0x6000..0x6800).contains(&a) {
            self.regs[0] = a as u8;
            self.base.set_prg_32k((a & 7) as isize);
            self.mirror(a & 32 != 0);
        } else if a >= 0x8000 && self.regs[0] & 4 != 0 {
            self.regs[1] = self.base.bus_conflict(a, v) & 3;
        }
        self.chr(u16::from(((self.regs[0] >> 1) & 12) | self.regs[1]));
    }
    fn gk_six(&mut self, a: u16, v: u8) {
        let r = &mut self.regs[usize::from((a >> 11) & 1)];
        if a & 0x2000 != 0 {
            *r = (*r & !64) | (v & 64);
        } else {
            *r = v;
        }
        let [inner, outer] = self.regs;
        let chr = ((inner >> 3) & 8) | (outer & 7);
        self.chr(u16::from(if inner & 128 == 0 {
            (chr & !3) | (inner & 3)
        } else {
            chr
        }));
        self.nrom(u16::from(outer >> 5), outer & 16 == 0);
        self.mirror(outer & 8 != 0);
    }
    fn outer_inner(&mut self, a: u16) {
        // 227 and 242 share most of their decoder. 242 can also select
        // a separate 128 KiB replacement ROM on a 640 KiB cartridge.
        let m227 = self.base.mapper_id == 227;
        let nrom = a & 128 != 0 || (!m227 && self.base.battery);
        let mut p = (a >> 2) & 31;
        if m227 {
            p |= (a >> 3) & 32;
        } else if self.base.prg_banks_16k() == 40 && a & 0x400 == 0 {
            p = 32 + (p & 7);
        }
        let passthrough = a & 1;
        let hi = if nrom {
            p | passthrough
        } else if a & 512 != 0 {
            p | 7
        } else if m227 && self.base.submapper == 2 {
            p & 32
        } else {
            p & !7
        };
        self.halves(p & !passthrough, hi);
        self.chr_locked = nrom && !self.base.battery && (!m227 || self.base.submapper != 0);
        self.pad_mask = if m227 && self.base.submapper == 1 && a & 0x400 != 0 {
            15
        } else if !m227 && a & 0x100 != 0 {
            31
        } else {
            0
        };
        self.mirror(a & 2 != 0);
    }
    fn golden_game(&mut self, a: u16, v: u8) {
        let pages = self.base.prg_banks_16k() as u16;
        if pages >= 72 && pages % 64 == 8 && self.reset_bank != 0 {
            let outer = pages - 8;
            self.halves(outer | u16::from(v & 7), outer | 7);
            self.mirror(false);
            self.chr_locked = false;
            self.open_prg = false;
            return;
        }
        let socket = (a >> 8) & 3;
        // Empty sockets float. The 2 MiB version uses sockets 0 and 2.
        let chip = match (pages / 64, socket) {
            (2, 2) | (3, 2) => 1,
            (3, 3) => 2,
            (1..=3, 1) => 4,
            (_, i) => i,
        };
        let p = chip * 32 + (a & 31);
        self.open_prg = p >= pages / 2;
        self.nrom(p * 2 + ((a >> 12) & 1), a & 0x800 != 0);
        self.chr_locked = a & 0x2400 == 0x2000;
        if a & 0x400 != 0 {
            self.base.set_mirroring(Mirroring::SingleScreenA);
        } else {
            self.mirror(a & 0x2000 != 0);
        }
    }
    fn latch(&mut self, a: u16, v: u8) {
        self.addr = a;
        match self.base.mapper_id {
            15 => self.contra(a, v),
            41 => self.caltron(a, v),
            57 => self.gk_six(a, v),
            58 | 213 => {
                self.nrom(a & 7, a & 64 != 0);
                self.chr((a >> 3) & 7);
                self.mirror(a & 128 != 0);
            }
            61 => {
                self.nrom(((a & 15) << 1) | ((a >> 5) & 1), a & 16 != 0);
                self.chr(if self.base.submapper == 1 {
                    ((a >> 7) & 30) | ((a >> 6) & 1)
                } else {
                    (a >> 8) & 15
                });
                self.mirror(a & 128 != 0);
            }
            62 => {
                self.nrom(((a >> 8) & 63) | (a & 64), a & 32 != 0);
                self.chr(((a & 31) << 2) | u16::from(v & 3));
                self.mirror(a & 128 != 0);
            }
            200 => {
                self.nrom(a & 255, true);
                self.chr(a & 255);
                self.mirror(a & if self.base.submapper == 1 { 4 } else { 8 } != 0);
            }
            201 => {
                self.base.set_prg_32k((a & 255) as isize);
                self.chr(a & 255);
            }
            202 => {
                let p = (a >> 1) & 7;
                self.nrom(p, a & 9 != 9);
                self.chr(p);
                self.mirror(a & 1 != 0);
            }
            203 => {
                let bits = self.base.bus_conflict(a, v);
                self.nrom(u16::from(bits >> 2), true);
                self.chr(u16::from(bits & 3));
            }
            212 => {
                self.nrom(a & 7, a & 0x4000 == 0);
                self.chr(a & 7);
                self.mirror(a & 8 != 0);
            }
            225 => {
                let high = (a >> 8) & 64;
                self.nrom(high | ((a >> 6) & 63), a & 0x1000 != 0);
                self.chr(high | (a & 63));
                self.mirror(a & 0x2000 != 0);
            }
            226 => {
                self.regs[(a & 1) as usize] = v;
                let [r, s] = self.regs;
                let mut outer = ((s & 1) << 1) | (r >> 7);
                if self.base.prg_banks_16k() == 96 {
                    outer = outer.saturating_sub(1);
                }
                self.nrom(u16::from((outer << 5) | (r & 31)), r & 32 != 0);
                self.mirror(r & 64 == 0);
                self.chr_locked = s & 2 != 0;
            }
            227 | 242 => self.outer_inner(a),
            228 => {
                let socket = (a >> 11) & 3;
                let chip = if self.base.prg_banks_16k() == 96 && socket == 3 {
                    2
                } else {
                    socket
                };
                self.open_prg = self.base.prg_banks_16k() == 96 && socket == 2;
                self.nrom((chip << 5) | ((a >> 6) & 31), a & 32 != 0);
                self.chr(((a & 15) << 2) | u16::from(v & 3));
                self.mirror(a & 0x2000 != 0);
            }
            229 => {
                self.nrom(if a & 30 == 0 { 0 } else { a & 31 }, a & 30 != 0);
                self.chr(a & 31);
                self.mirror(a & 32 != 0);
            }
            231 => {
                self.nrom(a & 30, a & 32 == 0);
                match (a >> 6) & 3 {
                    0 => self.base.set_mirroring(Mirroring::SingleScreenA),
                    1 => self.mirror(false),
                    2 => self.mirror(true),
                    _ => {
                        for i in 0..4 {
                            self.base
                                .set_nametable(i, NtSource::Ciram(u8::from(i != 0)));
                        }
                    }
                }
            }
            232 => {
                if a < 0xc000 {
                    self.regs[0] = if self.base.submapper == 1 {
                        ((v >> 2) & 2) | ((v >> 4) & 1)
                    } else {
                        (v >> 3) & 3
                    };
                } else {
                    self.regs[1] = v & 3;
                }
                let outer = u16::from(self.regs[0]) << 2;
                self.halves(outer | u16::from(self.regs[1]), outer | 3);
            }
            233 => {
                self.nrom(u16::from((v & 31) | self.reset_bank), v & 32 != 0);
                match v >> 6 {
                    0 => {
                        for i in 0..4 {
                            self.base
                                .set_nametable(i, NtSource::Ciram(u8::from(i == 3)));
                        }
                    }
                    1 => self.mirror(false),
                    2 => self.mirror(true),
                    _ => self.base.set_mirroring(Mirroring::SingleScreenB),
                }
            }
            235 => self.golden_game(a, v),
            241 => self.base.set_prg_32k(v as isize),
            _ => unreachable!(),
        }
    }
    fn read(&self, a: u16, b: u8) -> u8 {
        match (self.base.mapper_id, a) {
            (57, 0x5000..=0x6fff) => 0, // default DIP switches
            (200, 0x8000..=0xffff)
                if self.addr & 0xff0f == 0xf008
                    || (self.addr & 0xff0f == 0xf004 && self.base.prg_banks_16k() <= 4) =>
            {
                0
            }
            (212, 0x6000..=0x7fff) => (b & 127) | if a & 16 == 0 { 128 } else { 0 },
            (225, 0x5800..=0x5fff) => (b & 0xf0) | self.scratch[(a & 3) as usize],
            (241, 0x5000..=0x5fff) => b | 64, // speech ready, idle
            (_, 0x8000..=0xffff) if self.open_prg => b,
            _ => self
                .base
                .cpu_read(if a >= 0x8000 { a & !self.pad_mask } else { a }, b),
        }
    }
}
impl Mapper for Multicart {
    crate::mapper::impl_mapper_state!();

    fn base(&self) -> &CartBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut CartBase {
        &mut self.base
    }
    fn hooks(&self) -> crate::Hooks {
        crate::Hooks::NONE
    }
    fn name(&self) -> &'static str {
        match self.base.mapper_id {
            15 => "Contra Function 16",
            41 => "Caltron 6-in-1",
            57 => "GK 6-in-1",
            58 => "GK-192",
            61 => "NTDEC / GS-2017",
            62 => "Super 700-in-1",
            200 => "36-in-1",
            201 => "Novel Diamond",
            202 => "150-in-1",
            203 => "35-in-1",
            212 => "Super HiK",
            213 => "9999999-in-1",
            225 => "ET-4310",
            226 => "76-in-1",
            227 => "810449",
            228 => "Action 52",
            229 => "31-in-1",
            231 => "20-in-1",
            232 => "Camerica Quattro",
            233 => "42-in-1",
            235 => "Golden Game",
            241 => "BxROM / WXN",
            _ => "43272",
        }
    }
    fn cpu_read(&mut self, a: u16, b: u8) -> u8 {
        self.read(a, b)
    }
    fn cpu_peek(&self, a: u16) -> u8 {
        self.read(a, 0)
    }
    fn cpu_write(&mut self, a: u16, v: u8) {
        if self.base.mapper_id == 225 && (0x5800..0x6000).contains(&a) {
            self.scratch[(a & 3) as usize] = v & 15;
        } else if a >= 0x8000 || (self.base.mapper_id == 41 && (0x6000..0x6800).contains(&a)) {
            self.latch(a, v);
        } else if (0x6000..0x8000).contains(&a) {
            self.base.write_prg_ram(a, v);
        }
    }
    fn ppu_write(&mut self, a: u16, v: u8) {
        if a >= 0x2000 || !self.chr_locked {
            self.base.ppu_write(a, v);
        }
    }
    fn reset(&mut self, soft: bool) {
        self.regs = [0; 2];
        self.open_prg = false;
        self.pad_mask = 0;
        match self.base.mapper_id {
            233 => self.reset_bank = if soft { self.reset_bank ^ 32 } else { 0 },
            235 => self.reset_bank = if soft { self.reset_bank ^ 1 } else { 1 },
            _ => {}
        }
        self.latch(
            if self.base.mapper_id == 41 {
                0x6000
            } else {
                0x8000
            },
            0,
        );
    }
}
