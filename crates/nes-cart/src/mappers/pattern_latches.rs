//! Boards with edge-triggered CHR selects or additional PPU memory.
use super::{hv_mirroring, speech::Speech};
use crate::{CartBase, Mapper, Mirroring, RomInfo};
#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct PatternBoard {
    base: CartBase,
    latch: u8,
    inner: u8,
    speech: Option<Speech>,
    nt_active: bool,
    ram: Vec<u8>,
    banks: [u16; 8],
}
impl PatternBoard {
    fn restore_resources(&mut self, live: &mut Self) -> Result<(), String> {
        if self.ram.len() != live.ram.len() {
            return Err("Pattern RAM size differs".into());
        }
        Speech::attach_rom(&mut self.speech, &mut live.speech)
    }

    pub fn new(i: &RomInfo) -> Self {
        let mut base = CartBase::new(i);
        let mut ram = Vec::new();
        match i.mapper {
            77 => {
                base.ciram.resize(4096, 0);
                base.set_mirroring(Mirroring::FourScreen);
                ram.resize(6144, 0);
            }
            86 => {}
            96 => {
                base.chr.resize(32768, 0);
                base.set_mirroring(Mirroring::Vertical);
                base.set_chr_4k(1, 3);
            }
            _ => base.set_prg_16k(1, -1),
        }
        if i.mapper == 156 {
            base.set_mirroring(Mirroring::SingleScreenA);
        }
        base.prg_ram_enabled = i.mapper != 86 && (i.nes2 || i.battery);
        Self {
            base,
            latch: 0,
            inner: 0,
            speech: Speech::new(i),
            nt_active: false,
            ram,
            banks: [0; 8],
        }
    }
    fn oeka(&mut self) {
        self.base
            .set_chr_4k(0, ((self.latch & 4) | self.inner) as isize);
        self.base.set_chr_4k(1, ((self.latch & 4) | 3) as isize);
    }
}
impl Mapper for PatternBoard {
    crate::mapper::impl_mapper_state!(restore_resources);

    fn base(&self) -> &CartBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut CartBase {
        &mut self.base
    }
    fn hooks(&self) -> crate::Hooks {
        crate::Hooks { irq: false, ppu: crate::PpuSync::Loose, ..crate::Hooks::ALL }
    }
    fn name(&self) -> &'static str {
        match self.base.mapper_id {
            72 => "Jaleco JF-17",
            92 => "Jaleco JF-19",
            86 => "Jaleco JF-13",
            77 => "Irem LROG017",
            93 => "Sunsoft-2",
            96 => "Oeka Kids",
            _ => "Daou 306",
        }
    }
    fn cpu_write(&mut self, a: u16, v: u8) {
        if self.base.mapper_id == 86 {
            match a & 0x7000 {
                0x6000 => {
                    self.base.set_prg_32k(((v >> 4) & 3) as isize);
                    self.base.set_chr_8k(((v & 3) | ((v >> 4) & 4)) as isize);
                }
                0x7000 => {
                    if let Some(chip) = &mut self.speech {
                        chip.pins(v & 15, v & 32 == 0, v & 16 == 0);
                    }
                }
                _ => {}
            }
            return;
        }
        if a < 0x8000 {
            if a >= 0x6000 {
                self.base.write_prg_ram(a, v);
            }
            return;
        }
        if self.base.mapper_id == 156 {
            match a {
                0xc000..=0xc00f => {
                    let i = usize::from((a & 3) | ((a >> 1) & 4));
                    let r = &mut self.banks[i];
                    if a & 4 != 0 {
                        *r = (*r & 255) | (u16::from(v & 1) << 8);
                    } else {
                        *r = (*r & 256) | u16::from(v);
                    }
                    self.base.set_chr_1k(i, *r as isize);
                }
                0xc010 => self.base.set_prg_16k(0, (v & 15) as isize),
                0xc014 => self.base.set_mirroring(if v & 2 != 0 {
                    Mirroring::SingleScreenA
                } else {
                    hv_mirroring(v)
                }),
                _ => {}
            }
            return;
        }
        let v = self.base.bus_conflict(a, v);
        let rising = v & !self.latch;
        self.latch = v;
        match self.base.mapper_id {
            72 | 92 => {
                if let Some(chip) = &mut self.speech {
                    chip.pins(a as u8 & 31, v & 32 == 0, v & 16 == 0);
                }
                let upper = self.base.mapper_id == 92;
                if rising & 128 != 0 {
                    self.base.set_prg_16k(
                        usize::from(upper),
                        (v & if upper { 15 } else { 7 }) as isize,
                    );
                }
                if rising & 64 != 0 {
                    self.base.set_chr_8k((v & 15) as isize);
                }
            }
            77 => {
                self.base.set_prg_32k((v & 15) as isize);
                self.base.set_chr_2k(0, (v >> 4) as isize);
            }
            93 => {
                self.base.set_prg_16k(0, ((v >> 4) & 7) as isize);
                if !self.base.chr_is_ram {
                    self.base.set_chr_8k(((v & 7) | ((v >> 4) & 8)) as isize);
                }
            }
            96 => {
                self.base.set_prg_32k((v & 3) as isize);
                self.oeka();
            }
            _ => {}
        }
    }
    fn cpu_clock(&mut self) {
        if let Some(chip) = &mut self.speech {
            chip.clock();
        }
    }
    fn audio_output(&self) -> f32 {
        self.speech.as_ref().map_or(0.0, Speech::output)
    }
    fn reset(&mut self, _: bool) {
        if let Some(chip) = &mut self.speech {
            chip.pins(0, true, false);
        }
    }
    fn ppu_bus_address(&mut self, a: u16) {
        if self.base.mapper_id == 96 {
            let nt = a >> 12 == 2;
            if nt && !self.nt_active {
                self.inner = ((a >> 8) & 3) as u8;
                self.oeka();
            }
            self.nt_active = nt;
        }
    }
    fn ppu_peek(&self, a: u16) -> u8 {
        match self.base.mapper_id {
            77 if (0x800..0x2000).contains(&a) => self.ram[a as usize - 0x800],
            77 if a >= 0x3000 => a as u8,
            93 if a < 0x2000 && self.base.chr_is_ram && self.latch & 1 == 0 => a as u8,
            _ => self.base.ppu_read(a),
        }
    }
    fn ppu_read(&mut self, a: u16) -> u8 {
        self.ppu_peek(a)
    }
    fn ppu_write(&mut self, a: u16, v: u8) {
        match self.base.mapper_id {
            77 if (0x800..0x2000).contains(&a) => self.ram[a as usize - 0x800] = v,
            77 if a >= 0x3000 => {}
            93 if a < 0x2000 && self.latch & 1 == 0 => {}
            _ => self.base.ppu_write(a, v),
        }
    }
}

#[test]
fn restore_rejects_missing_irem_pattern_ram() {
    use crate::mapper::rejects;
    let mut m = PatternBoard::new(&super::tests::info(77, 0, 2, 1));
    rejects(&mut m, |s| s.ram.clear());
}
