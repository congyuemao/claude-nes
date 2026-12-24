use super::mmc5_audio::Audio;
use crate::{CartBase, Mapper, RomInfo};

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Mmc5 {
    base: CartBase,
    prg: [u8; 5],
    prg_mode: u8,
    ram_windows: [Option<u8>; 5],
    protection: [u8; 2],
    chr: [u16; 12],
    chr_mode: u8,
    upper: u8,
    last_bg: bool,
    nt: u8,
    fill: [u8; 2],
    #[serde(with = "crate::byte_array")]
    ex: [u8; 1024],
    ex_mode: u8,
    attribute: u8,
    tall: bool,
    rendering: bool,
    frame: bool,
    last_addr: u16,
    repeated: u8,
    fetch: u8,
    idle: u8,
    line: u8,
    target: u8,
    irq_enabled: bool,
    pending: bool,
    split_control: u8,
    split_scroll: u8,
    split_y: u8,
    split_bank: u8,
    factors: [u8; 2],
    audio: Audio,
}
impl Mmc5 {
    pub fn new(info: &RomInfo) -> Self {
        let mut m = Self {
            base: CartBase::new(info),
            prg: [0, 0, 0, 0, 255],
            prg_mode: 3,
            ram_windows: [None; 5],
            protection: [0; 2],
            chr: [0; 12],
            chr_mode: 3,
            upper: 0,
            last_bg: false,
            nt: 0,
            fill: [0; 2],
            ex: [0; 1024],
            ex_mode: 0,
            attribute: 0,
            tall: false,
            rendering: false,
            frame: false,
            last_addr: 0xffff,
            repeated: 0,
            fetch: 0,
            idle: 3,
            line: 0,
            target: 0,
            irq_enabled: false,
            pending: false,
            split_control: 0,
            split_scroll: 0,
            split_y: 0,
            split_bank: 0,
            factors: [0xff; 2],
            audio: Audio::default(),
        };
        // iNES cannot describe the two WRAM chip sizes. A full pair of 32 KiB
        // chips supports banked saves on legacy Koei images.
        if !info.nes2 {
            m.base.prg_ram.resize(65536, 0);
        }
        if m.base.battery {
            // On ETROM, with two chips, the battery keeps the first one.
            m.base.battery_offset = 0;
            if !info.nes2 {
                m.base.battery_len = m.base.prg_ram.len();
            }
        }
        m.sync_prg();
        m
    }
    fn prg_page(&self, slot: usize) -> (u8, Option<u8>) {
        let mask = match self.prg_mode {
            0 => 3,
            1 => 1,
            2 if slot < 2 => 1,
            _ => 0,
        };
        let register = slot | mask;
        let value = self.prg[register + 1];
        let bank = (value & !(mask as u8)) | (slot & mask) as u8;
        (bank & 127, (register != 3 && value & 128 == 0).then_some(bank))
    }

    fn sync_prg(&mut self) {
        self.ram_windows[0] = Some(self.prg[0]);
        for slot in 0..4 {
            let (rom, ram) = self.prg_page(slot);
            self.base.set_prg_8k(slot, rom as isize);
            self.ram_windows[slot + 1] = ram;
        }
    }

    fn restore(&mut self, _live: &Self) -> Result<(), String> {
        if self.prg_mode > 3 || self.chr_mode > 3 || self.ex_mode > 3 || self.upper > 3
            || self.chr.iter().any(|&page| page > 0x3ff)
            || self.ram_windows[0] != Some(self.prg[0])
            || (0..4).any(|slot| self.ram_windows[slot + 1] != self.prg_page(slot).1)
        {
            return Err("Invalid MMC5 mode or bank".into());
        }
        self.audio.validate()
    }

    fn ram_offset(&self, bank: u8, addr: u16) -> Option<usize> {
        let bank = (bank & 15) as usize;
        let page = match self.base.prg_ram.len() {
            0 => return None,
            0x4000 => (bank & 4) >> 2, // two 8K chips, separate chip selects
            n if n <= 0x8000 && bank & 4 != 0 => return None,
            _ => bank,
        };
        Some((page * 8192 + (addr as usize & 8191)) % self.base.prg_ram.len())
    }
    fn cpu_value(&self, addr: u16, bus: u8) -> u8 {
        match addr {
            0x5010 | 0x5015 => self.audio.status(addr, bus),
            0x5204 => (bus & 0x3f) | (u8::from(self.frame) << 6) | (u8::from(self.pending) << 7),
            0x5205 | 0x5206 => (u16::from(self.factors[0]) * u16::from(self.factors[1]))
                .to_le_bytes()[(addr - 0x5205) as usize],
            0x5c00..=0x5fff if self.ex_mode >= 2 => self.ex[addr as usize & 1023],
            0x6000..=0xffff => match self.ram_windows[(addr as usize >> 13) - 3] {
                Some(bank) => self
                    .ram_offset(bank, addr)
                    .map_or(bus, |i| self.base.prg_ram[i]),
                None => self.base.read_prg(addr),
            },
            _ => bus,
        }
    }
    fn sprite(&self) -> bool {
        (128..160).contains(&self.fetch)
    }
    fn extended(&self) -> bool {
        self.rendering && self.frame && self.ex_mode == 1 && !self.sprite()
    }
    fn next_split_y(y: u8) -> u8 {
        if y == 239 {
            0
        } else {
            y.wrapping_add(1)
        }
    }
    fn split_tile(&self) -> Option<usize> {
        if !self.frame || !self.rendering || self.ex_mode > 1 || self.split_control & 128 == 0 {
            return None;
        }
        // The first two visible tiles were prefetched at the end of the prior
        // scanline. Sprite slots and the two trailing dummy fetches have no tile.
        let (column, y) = match self.fetch / 4 {
            n @ 0..=29 => (n + 2, self.split_y),
            n @ 40..=41 => (n - 40, Self::next_split_y(self.split_y)),
            _ => return None,
        };
        let right = column >= self.split_control & 31;
        (right == (self.split_control & 64 != 0))
            .then_some(usize::from(y & 0xf8) * 4 + usize::from(column))
    }
    fn pattern(&self, addr: u16) -> usize {
        if self.split_tile().is_some() {
            // ExROM production boards use CL wiring. The PPU supplies fine Y.
            return (usize::from(self.split_bank) * 4096 + (addr as usize & 4095))
                % self.base.chr.len();
        }
        if self.extended() {
            let bank = usize::from(self.upper) * 64 + usize::from(self.attribute & 63);
            return (bank * 4096 + (addr as usize & 4095)) % self.base.chr.len();
        }
        let pages = 8 >> self.chr_mode;
        let page = addr as usize >> 10;
        let reg = page | (pages - 1);
        let bg = self.tall
            && if self.frame {
                self.rendering && !self.sprite()
            } else {
                self.last_bg
            };
        let bank = self.chr[if bg { 8 + (reg & 3) } else { reg }] as usize;
        (((bank & !(pages - 1)) | (page & (pages - 1))) * 1024 + (addr as usize & 1023))
            % self.base.chr.len()
    }
    fn source(&self, addr: u16) -> u8 {
        (self.nt >> (((addr >> 10) & 3) * 2)) & 3
    }
    fn end_frame(&mut self) {
        self.frame = false;
        self.repeated = 0;
        self.line = 0;
    }
}
impl Mapper for Mmc5 {
    crate::mapper::impl_mapper_state!(restore);

    fn name(&self) -> &'static str {
        "MMC5"
    }
    fn base(&self) -> &CartBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut CartBase {
        &mut self.base
    }
    fn cpu_peek(&self, addr: u16) -> u8 {
        self.cpu_value(addr, 0)
    }
    fn cpu_read(&mut self, addr: u16, bus: u8) -> u8 {
        let value = self.cpu_value(addr, bus);
        match addr {
            0x5010 => self.audio.ack(),
            0x5204 => self.pending = false,
            0x8000..=0xbfff => self.audio.rom_read(value),
            0xfffa | 0xfffb => {
                self.end_frame();
                self.pending = false;
            }
            _ => {}
        }
        value
    }
    fn cpu_write(&mut self, addr: u16, v: u8) {
        match addr {
            0x5000..=0x5015 => self.audio.write(addr, v),
            0x5100 => {
                self.prg_mode = v & 3;
                self.sync_prg();
            }
            0x5101 => self.chr_mode = v & 3,
            0x5102 | 0x5103 => self.protection[(addr & 1) as usize] = v & 3,
            0x5104 => self.ex_mode = v & 3,
            0x5105 => self.nt = v,
            0x5106 => self.fill[0] = v,
            0x5107 => self.fill[1] = (v & 3) * 0x55,
            0x5113..=0x5117 => {
                self.prg[(addr - 0x5113) as usize] = v;
                self.sync_prg();
            }
            0x5120..=0x512b => {
                // The ten physical bank bits latch in the write-time mode. Lower
                // passthrough bits are only visible if the mode changes later.
                let raw = u16::from(v) | (u16::from(self.upper) << 8);
                self.chr[(addr & 15) as usize] = ((raw << (3 - self.chr_mode)) & 0x3ff) | (raw & 1);
                self.last_bg = addr >= 0x5128;
            }
            0x5130 => self.upper = v & 3,
            0x5200 => self.split_control = v,
            0x5201 => self.split_scroll = v,
            0x5202 => self.split_bank = v,
            0x5203 => self.target = v,
            0x5204 => self.irq_enabled = v & 128 != 0,
            0x5205 | 0x5206 => self.factors[(addr - 0x5205) as usize] = v,
            0x5c00..=0x5fff if self.ex_mode != 3 => {
                self.ex[addr as usize & 1023] = if self.ex_mode == 2 || self.frame {
                    v
                } else {
                    0
                };
            }
            0x6000..=0xffff if self.protection == [2, 1] => {
                if let Some(i) = self.ram_windows[(addr as usize >> 13) - 3]
                    .and_then(|b| self.ram_offset(b, addr))
                {
                    self.base.prg_ram[i] = v;
                }
            }
            _ => {}
        }
    }
    fn snoop_cpu_write(&mut self, addr: u16, v: u8) {
        match addr {
            0x2000 => self.tall = v & 32 != 0,
            0x2001 => {
                let enabled = v & 0x18 != 0;
                if enabled && !self.rendering {
                    self.end_frame();
                    self.pending = false;
                }
                self.rendering = enabled;
            }
            _ => {}
        }
    }
    fn ppu_bus_address(&mut self, addr: u16) {
        self.idle = 0;
        self.fetch = self.fetch.saturating_add(1);
        self.repeated = if (0x2000..0x3000).contains(&addr) && addr == self.last_addr {
            self.repeated.saturating_add(1)
        } else {
            1
        };
        self.last_addr = addr;
        if self.repeated == 3 {
            self.fetch = 0;
            if self.frame {
                self.line = self.line.wrapping_add(1);
                self.split_y = Self::next_split_y(self.split_y);
                if self.line == self.target && self.target != 0 {
                    self.pending = true;
                }
            } else {
                self.frame = true;
                self.line = 0;
                self.split_y = self.split_scroll;
            }
        }
        if self.extended() && (0x2000..0x3000).contains(&addr) && self.fetch & 3 == 0 {
            self.attribute = self.ex[addr as usize & 1023];
        }
    }
    fn ppu_peek(&self, addr: u16) -> u8 {
        if addr < 0x2000 {
            return self.base.chr[self.pattern(addr)];
        }
        let off = addr as usize & 1023;
        if let Some(tile) = self.split_tile() {
            if self.fetch & 3 == 0 {
                return self.ex[tile];
            }
            if self.fetch & 3 == 1 {
                let attr = 0x3c0 | ((tile >> 4) & 0x38) | ((tile >> 2) & 7);
                let shift = ((tile >> 4) & 4) | (tile & 2);
                return ((self.ex[attr] >> shift) & 3) * 0x55;
            }
        }
        if self.extended() && off >= 960 && self.fetch & 3 == 1 {
            return (self.attribute >> 6) * 0x55;
        }
        match self.source(addr) {
            src @ 0..=1 => self.base.ciram[src as usize * 1024 + off],
            2 if self.ex_mode < 2 => self.ex[off],
            2 => 0,
            _ => self.fill[usize::from(off >= 960)],
        }
    }
    fn ppu_read(&mut self, addr: u16) -> u8 {
        self.ppu_peek(addr)
    }
    fn ppu_write(&mut self, addr: u16, v: u8) {
        let off = addr as usize & 1023;
        if addr < 0x2000 {
            if self.base.chr_is_ram {
                let i = self.pattern(addr);
                self.base.chr[i] = v;
            }
        } else {
            match self.source(addr) {
                src @ 0..=1 => self.base.ciram[src as usize * 1024 + off] = v,
                2 if self.ex_mode < 2 => self.ex[off] = v,
                _ => {}
            }
        }
    }
    fn cpu_clock(&mut self) {
        if self.idle < 3 {
            self.idle += 1;
            if self.idle == 3 {
                self.end_frame();
            }
        }
        self.audio.clock();
    }
    fn irq(&self) -> bool {
        (self.pending && self.irq_enabled) || self.audio.irq()
    }
    fn audio_output(&self) -> f32 {
        self.audio.output()
    }
    /// The chip notices the reset button by the pause in M2 and restores
    /// these registers, among them the bank with the reset vector. The other
    /// bank numbers stay (NESdev wiki, "MMC5": "Reset detection").
    fn reset(&mut self, _: bool) {
        self.end_frame();
        self.prg_mode = 3;
        self.prg[4] = 0xff;
        self.sync_prg();
        self.protection = [1, 2];
        self.ex_mode = 3;
        self.upper = 0;
        self.split_control = 0;
        self.split_scroll = 0;
        self.irq_enabled = false;
        self.pending = false;
        self.audio = Audio::default();
    }
}

#[test]
fn restore_rejects_invalid_modes_and_pages() {
    use crate::mapper::rejects;
    let mut m = Mmc5::new(&super::tests::info(5, 0, 2, 1));
    rejects(&mut m, |s| s.prg_mode = 4);
    rejects(&mut m, |s| s.chr_mode = 4);
    rejects(&mut m, |s| s.ex_mode = 4);
    rejects(&mut m, |s| s.upper = 4);
    rejects(&mut m, |s| s.chr[0] = 1024);
    rejects(&mut m, |s| s.ram_windows[4] = Some(0));
}
