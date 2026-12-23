use super::vrc::{mirroring, VrcIrq};
use crate::{CartBase, Mapper, NtSource, RomInfo};

#[derive(serde::Serialize, serde::Deserialize, Default, Copy, Clone)]
struct Oscillator {
    control: u8,
    period: u16,
    timer: u16,
    enabled: bool,
    step: u8,
    accumulator: u8,
}

impl Oscillator {
    fn write(&mut self, port: u16, value: u8) {
        match port {
            0 => self.control = value,
            1 => self.period = (self.period & 0xf00) | u16::from(value),
            _ => {
                self.period = (self.period & 255) | (u16::from(value & 15) << 8);
                self.enabled = value & 128 != 0;
                if !self.enabled {
                    self.step = 0;
                    self.accumulator = 0;
                }
            }
        }
    }
    fn clock(&mut self, shift: u8, saw: bool) {
        if !self.enabled {
            return;
        }
        if self.timer != 0 {
            self.timer -= 1;
            return;
        }
        self.timer = self.period >> shift;
        if saw {
            self.step += 1;
            if self.step == 14 {
                self.step = 0;
                self.accumulator = 0;
            } else if self.step & 1 == 0 {
                self.accumulator = self.accumulator.wrapping_add(self.control & 63);
            }
        } else {
            self.step = self.step.wrapping_sub(1) & 15;
        }
    }
    fn pulse(&self) -> u8 {
        if self.enabled && (self.control & 128 != 0 || self.step <= (self.control >> 4) & 7) {
            self.control & 15
        } else {
            0
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Vrc6 {
    base: CartBase,
    irq: VrcIrq,
    mode: u8,
    banks: [u8; 8],
    audio: [Oscillator; 3],
    speed: u8,
}

impl Vrc6 {
    fn restore(&mut self, _live: &Self) -> Result<(), String> {
        if self.audio[2].step >= 14 || self.audio[..2].iter().any(|osc| osc.step > 15) {
            return Err("Invalid VRC6 oscillator step".into());
        }
        self.irq.validate()
    }

    pub fn new(info: &RomInfo) -> Self {
        let mut base = CartBase::new(info);
        base.prg_ram_enabled = false;
        base.set_prg_8k(3, -1);
        let mut m = Self {
            base,
            irq: VrcIrq::default(),
            mode: 0,
            banks: [0; 8],
            audio: Default::default(),
            speed: 0,
        };
        m.sync();
        m
    }
    fn sync(&mut self) {
        let mode = self.mode & 3;
        for slot in 0..8 {
            let pair = mode == 1 || (mode >= 2 && slot >= 4);
            let register = if mode == 1 {
                slot / 2
            } else if pair {
                4 + (slot - 4) / 2
            } else {
                slot
            };
            let mut bank = self.banks[register];
            if pair && self.mode & 0x20 != 0 {
                bank = (bank & !1) | (slot as u8 & 1);
            }
            self.base.set_chr_1k(slot, bank as isize);
        }
        let nt_layout = match self.mode & 0x2f {
            0x20 | 0x27 => Some(0),
            0x23 | 0x24 => Some(1),
            0x28 | 0x2f => Some(2),
            0x2b | 0x2c => Some(3),
            _ => None,
        };
        if self.mode & 16 == 0 {
            if let Some(layout) = nt_layout {
                self.base.set_mirroring(mirroring(layout));
                return;
            }
        }
        for slot in 0..4 {
            let register = match self.mode & 7 {
                0 | 6 | 7 => 6 + slot / 2,
                1 | 5 => 4 + slot,
                _ => 6 + slot % 2,
            };
            let bank = self.banks[register];
            let bank = match nt_layout {
                Some(0) => (bank & !1) | (slot as u8 & 1),
                Some(1) => (bank & !1) | (slot as u8 >> 1),
                Some(layout) => (bank & !1) | (layout & 1),
                None => bank,
            };
            let source = if self.mode & 16 != 0 {
                NtSource::Chr(bank as u32)
            } else {
                NtSource::Ciram(bank & 1)
            };
            self.base.set_nametable(slot, source);
        }
    }
}
impl Mapper for Vrc6 {
    crate::mapper::impl_mapper_state!(restore);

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
        "VRC6"
    }
    fn cpu_write(&mut self, addr: u16, value: u8) {
        let port = if self.base.mapper_id == 26 {
            ((addr & 1) << 1) | ((addr >> 1) & 1)
        } else {
            addr & 3
        };
        match addr >> 12 {
            6 | 7 => self.base.write_prg_ram(addr, value),
            8 => self.base.set_prg_16k(0, (value & 15) as isize),
            9..=11 if port < 3 => self.audio[(addr as usize >> 12) - 9].write(port, value),
            9 => self.speed = value,
            11 => {
                self.mode = value;
                self.base.prg_ram_enabled = value & 128 != 0;
                self.sync();
            }
            12 => self.base.set_prg_8k(2, (value & 31) as isize),
            13 | 14 => {
                self.banks[((addr as usize >> 12) - 13) * 4 + port as usize] = value;
                self.sync();
            }
            15 => match port {
                0 => self.irq.latch = value,
                1 => self.irq.control(value),
                2 => self.irq.acknowledge(),
                _ => {}
            },
            _ => {}
        }
    }
    fn cpu_clock(&mut self) {
        self.irq.clock();
        if self.speed & 1 == 0 {
            let shift = if self.speed & 4 != 0 {
                8
            } else {
                (self.speed & 2) * 2
            };
            for (i, osc) in self.audio.iter_mut().enumerate() {
                osc.clock(shift, i == 2);
            }
        }
    }
    fn audio_output(&self) -> f32 {
        // Common DAC step for all three voices. One full pulse approximates one 2A03 pulse.
        f32::from(self.audio[0].pulse() + self.audio[1].pulse() + (self.audio[2].accumulator >> 3))
            * (0.15 / 15.0)
    }
    fn irq(&self) -> bool {
        self.irq.pending
    }
    fn reset(&mut self, _: bool) {
        self.irq = VrcIrq::default();
        self.audio = Default::default();
        self.speed = 0;
    }
}

#[test]
fn restore_rejects_invalid_saw_step() {
    use crate::mapper::rejects;
    let mut m = Vrc6::new(&super::tests::info(24, 0, 2, 1));
    rejects(&mut m, |s| s.audio[2].step = 14);
}
