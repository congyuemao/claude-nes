//! Sunsoft FME-7 / 5B. The PSG has a shared noise source and envelope.
use super::vrc::mirroring;
use crate::{CartBase, Mapper, RomInfo};

#[derive(serde::Serialize, serde::Deserialize)]
struct Psg {
    select: u8,
    regs: [u8; 16],
    divider: u8,
    tone: [bool; 3],
    timers: [u16; 3],
    noise_timer: u8,
    noise: u32,
    env_timer: u16,
    env_step: u8,
    ascending: bool,
    holding: bool,
    #[serde(skip)]
    levels: [f32; 32],
}
impl Default for Psg {
    fn default() -> Self {
        Self {
            select: 0,
            regs: [0; 16],
            divider: 0,
            tone: [false; 3],
            timers: [0; 3],
            noise_timer: 0,
            noise: 1,
            env_timer: 0,
            env_step: 0,
            ascending: false,
            holding: false,
            // YM2149 DAC steps are about 1.5 dB. A full-level 5B channel is
            // roughly twice as loud as a full 2A03 pulse on the Gimmick board.
            levels: std::array::from_fn(|i| {
                if i < 2 {
                    0.0
                } else {
                    0.30 * 10f32.powf((i as f32 - 31.0) * 1.5 / 20.0)
                }
            }),
        }
    }
}
impl Psg {
    fn write(&mut self, value: u8) {
        if self.select >= 16 {
            return;
        }
        self.regs[self.select as usize] = value;
        if self.select == 13 {
            self.env_step = 0;
            self.env_timer = 0;
            self.ascending = value & 4 != 0;
            self.holding = false;
        }
    }
    fn clock(&mut self) {
        self.divider = self.divider.wrapping_add(1);
        if self.divider & 15 != 0 {
            return;
        }
        for i in 0..3 {
            let period = u16::from_le_bytes([self.regs[i * 2], self.regs[i * 2 + 1] & 15]);
            self.timers[i] += 1;
            if self.timers[i] >= period {
                self.timers[i] = 0;
                self.tone[i] = !self.tone[i];
            }
        }
        if self.divider & 31 == 0 {
            self.noise_timer += 1;
            if self.noise_timer >= self.regs[6] & 31 {
                self.noise_timer = 0;
                let feedback = (self.noise ^ (self.noise >> 3)) & 1;
                self.noise = (self.noise >> 1) | (feedback << 16);
            }
        }
        if self.holding {
            return;
        }
        self.env_timer += 1;
        if self.env_timer < u16::from_le_bytes([self.regs[11], self.regs[12]]) {
            return;
        }
        self.env_timer = 0;
        if self.env_step < 31 {
            self.env_step += 1;
            return;
        }
        let shape = self.regs[13];
        self.holding = shape & 8 == 0 || shape & 1 != 0;
        if shape & 8 == 0 {
            self.ascending = false;
        } else if shape & 2 != 0 {
            self.ascending = !self.ascending;
        }
        self.env_step = if self.holding { 31 } else { 0 };
    }
    fn output(&self) -> f32 {
        let mixer = self.regs[7];
        let env = if self.ascending {
            self.env_step
        } else {
            31 - self.env_step
        };
        (0..3)
            .map(|i| {
                let vol = self.regs[8 + i];
                let level = if vol & 16 != 0 {
                    env
                } else {
                    (vol & 15) * 2 + 1
                };
                if (mixer & (1 << i) != 0 || self.tone[i])
                    && (mixer & (8 << i) != 0 || self.noise & 1 != 0)
                {
                    self.levels[level as usize]
                } else {
                    0.0
                }
            })
            .sum()
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Fme7 {
    base: CartBase,
    command: u8,
    window: u8,
    irq_control: u8,
    counter: u16,
    pending: bool,
    psg: Psg,
}
impl Fme7 {
    fn restore_resources(&mut self, live: &mut Self) -> Result<(), String> {
        let psg = &self.psg;
        if psg.env_step >= 32 || psg.env_timer == u16::MAX
            || psg.noise_timer >= 31 || psg.timers.iter().any(|&n| n >= 4095)
        {
            return Err("Invalid Sunsoft 5B envelope or timer".into());
        }
        self.psg.levels = live.psg.levels;
        Ok(())
    }

    pub fn new(info: &RomInfo) -> Self {
        let mut base = CartBase::new(info);
        base.set_prg_8k(3, -1);
        base.prg_ram_enabled = false;
        Self {
            base,
            command: 0,
            window: 0,
            irq_control: 0,
            counter: 0,
            pending: false,
            psg: Psg::default(),
        }
    }
    fn read(&self, addr: u16, bus: u8) -> u8 {
        if (0x6000..0x8000).contains(&addr) && self.window & 64 == 0 {
            let offset = (self.window as usize & 63) * 8192 + (addr as usize & 8191);
            self.base.prg_rom[offset % self.base.prg_rom.len()]
        } else {
            self.base.cpu_read(addr, bus)
        }
    }
}
impl Mapper for Fme7 {
    crate::mapper::impl_mapper_state!(restore_resources);

    fn name(&self) -> &'static str {
        "Sunsoft FME-7 / 5B"
    }
    fn base(&self) -> &CartBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut CartBase {
        &mut self.base
    }
    fn hooks(&self) -> crate::Hooks {
        crate::Hooks { ppu_bus_address: false, ppu: crate::PpuSync::Loose, ..crate::Hooks::ALL }
    }
    fn cpu_read(&mut self, addr: u16, bus: u8) -> u8 {
        self.read(addr, bus)
    }
    fn cpu_peek(&self, addr: u16) -> u8 {
        self.read(addr, 0)
    }
    fn cpu_write(&mut self, addr: u16, value: u8) {
        match addr >> 13 {
            3 => self.base.write_prg_ram(addr, value),
            4 => self.command = value & 15,
            5 => match self.command {
                0..=7 => self.base.set_chr_1k(self.command as usize, value as isize),
                8 => {
                    self.window = value;
                    self.base.prg_ram_enabled = value & 0xc0 == 0xc0;
                    self.base.set_prg_ram_8k((value & 63) as usize);
                }
                9..=11 => self
                    .base
                    .set_prg_8k((self.command - 9) as usize, (value & 63) as isize),
                12 => self.base.set_mirroring(mirroring(value)),
                13 => {
                    self.irq_control = value;
                    self.pending = false;
                }
                14 => self.counter = (self.counter & 0xff00) | value as u16,
                _ => self.counter = (self.counter & 255) | ((value as u16) << 8),
            },
            6 => self.psg.select = value,
            7 => self.psg.write(value),
            _ => {}
        }
    }
    fn cpu_clock(&mut self) {
        if self.irq_control & 128 != 0 {
            if self.counter == 0 && self.irq_control & 1 != 0 {
                self.pending = true;
            }
            self.counter = self.counter.wrapping_sub(1);
        }
        self.psg.clock();
    }
    fn audio_output(&self) -> f32 {
        self.psg.output()
    }
    fn irq(&self) -> bool {
        self.pending
    }
    fn reset(&mut self, _: bool) {
        self.pending = false;
        self.irq_control = 0;
        self.psg = Psg::default();
    }
}

#[test]
fn restore_rejects_invalid_envelope_and_psg_timers() {
    use crate::mapper::rejects;
    let mut m = Fme7::new(&super::tests::info(69, 0, 2, 1));
    rejects(&mut m, |s| s.psg.env_step = 32);
    rejects(&mut m, |s| s.psg.noise_timer = 255);
    rejects(&mut m, |s| s.psg.timers[1] = u16::MAX);
    rejects(&mut m, |s| s.psg.env_timer = u16::MAX);
}
