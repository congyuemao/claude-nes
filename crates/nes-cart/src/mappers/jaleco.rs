use super::{speech::Speech, vrc::mirroring};
use crate::{CartBase, Mapper, RomInfo};
#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Ss88006 {
    base: CartBase,
    banks: [u8; 12],
    speech: Option<Speech>,
    latch: u16,
    counter: u16,
    mask: u16,
    enabled: bool,
    pending: bool,
}
impl Ss88006 {
    fn restore_resources(&mut self, live: &mut Self) -> Result<(), String> {
        Speech::attach_rom(&mut self.speech, &mut live.speech)
    }

    pub fn new(i: &RomInfo) -> Self {
        let mut base = CartBase::new(i);
        base.set_prg_8k(3, -1);
        base.prg_ram_enabled = false;
        Self {
            base,
            banks: [0; 12],
            speech: Speech::new(i),
            latch: 0,
            counter: 0,
            mask: 65535,
            enabled: false,
            pending: false,
        }
    }
}
impl Mapper for Ss88006 {
    crate::mapper::impl_mapper_state!(restore_resources);

    fn base(&self) -> &CartBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut CartBase {
        &mut self.base
    }
    fn hooks(&self) -> crate::Hooks {
        crate::Hooks { ppu_bus_address: false, ppu: crate::PpuSync::Loose, ..crate::Hooks::ALL }
    }
    fn name(&self) -> &'static str {
        "Jaleco SS88006"
    }
    fn cpu_write(&mut self, a: u16, v: u8) {
        let port = a & 3;
        match a >> 12 {
            6 | 7 => self.base.write_prg_ram(a, v),
            9 if port == 2 => {
                self.base.prg_ram_enabled = v & 1 != 0;
                self.base.prg_ram_writable = v & 2 != 0;
            }
            9 if port == 3 => {}
            8..=13 => {
                let i = (((a >> 12) - 8) * 2 + port / 2) as usize;
                let shift = (port & 1) * 4;
                self.banks[i] = (self.banks[i] & !(15 << shift)) | ((v & 15) << shift);
                if i < 3 {
                    self.base.set_prg_8k(i, (self.banks[i] & 63) as isize);
                } else {
                    self.base.set_chr_1k(i - 4, self.banks[i] as isize);
                }
            }
            14 => {
                let shift = port * 4;
                self.latch = (self.latch & !(15 << shift)) | (u16::from(v & 15) << shift);
            }
            15 => match port {
                0 => {
                    self.counter = self.latch;
                    self.pending = false;
                }
                1 => {
                    self.mask = if v & 8 != 0 {
                        15
                    } else if v & 4 != 0 {
                        255
                    } else if v & 2 != 0 {
                        4095
                    } else {
                        65535
                    };
                    self.enabled = v & 1 != 0;
                    self.pending = false;
                }
                2 => self
                    .base
                    .set_mirroring(mirroring(if v & 2 == 0 { v ^ 1 } else { v })),
                _ => {
                    if let Some(chip) = &mut self.speech {
                        chip.pins(v >> 2, v & 1 != 0, v & 2 != 0);
                    }
                }
            },
            _ => {}
        }
    }
    fn audio_output(&self) -> f32 {
        self.speech.as_ref().map_or(0.0, Speech::output)
    }
    fn cpu_clock(&mut self) {
        if let Some(chip) = &mut self.speech {
            chip.clock();
        }
        if self.enabled {
            if self.counter & self.mask == 0 {
                self.pending = true;
            }
            self.counter = (self.counter & !self.mask) | (self.counter.wrapping_sub(1) & self.mask);
        }
    }
    fn irq(&self) -> bool {
        self.pending
    }
    fn reset(&mut self, _: bool) {
        if let Some(chip) = &mut self.speech {
            chip.pins(0, true, false);
        }
        self.enabled = false;
        self.pending = false;
    }
}
