//! VRC7 and its six-channel two-operator OPLL. The envelope rates are
//! continuous approximations to Yamaha's stepped logarithmic envelopes.
use super::vrc::{mirroring, VrcIrq};
use crate::{CartBase, Mapper, RomInfo};

// Instrument ROM dump published on NESdev's VRC7 audio page.
const PATCH: [[u8; 8]; 16] = [
    [0; 8],
    [0x03, 0x21, 0x05, 0x06, 0xe8, 0x81, 0x42, 0x27],
    [0x13, 0x41, 0x14, 0x0d, 0xd8, 0xf6, 0x23, 0x12],
    [0x11, 0x11, 0x08, 0x08, 0xfa, 0xb2, 0x20, 0x12],
    [0x31, 0x61, 0x0c, 0x07, 0xa8, 0x64, 0x61, 0x27],
    [0x32, 0x21, 0x1e, 0x06, 0xe1, 0x76, 0x01, 0x28],
    [0x02, 0x01, 0x06, 0x00, 0xa3, 0xe2, 0xf4, 0xf4],
    [0x21, 0x61, 0x1d, 0x07, 0x82, 0x81, 0x11, 0x07],
    [0x23, 0x21, 0x22, 0x17, 0xa2, 0x72, 0x01, 0x17],
    [0x35, 0x11, 0x25, 0x00, 0x40, 0x73, 0x72, 0x01],
    [0xb5, 0x01, 0x0f, 0x0f, 0xa8, 0xa5, 0x51, 0x02],
    [0x17, 0xc1, 0x24, 0x07, 0xf8, 0xf8, 0x22, 0x12],
    [0x71, 0x23, 0x11, 0x06, 0x65, 0x74, 0x18, 0x16],
    [0x01, 0x02, 0xd3, 0x05, 0xc9, 0x95, 0x03, 0x02],
    [0x61, 0x63, 0x0c, 0x00, 0x94, 0xc0, 0x33, 0xf6],
    [0x21, 0x72, 0x0d, 0x00, 0xc1, 0xd5, 0x56, 0x06],
];
const MULT: [f32; 16] = [
    0.5, 1., 2., 3., 4., 5., 6., 7., 8., 9., 10., 10., 12., 12., 15., 15.,
];
#[derive(serde::Serialize, serde::Deserialize, Default, Clone, Copy, PartialEq)]
enum Stage {
    #[default]
    Off,
    Attack,
    Decay,
    Sustain,
    Release,
}
#[derive(serde::Serialize, serde::Deserialize, Default, Clone, Copy)]
struct Operator {
    phase: f32,
    db: f32,
    stage: Stage,
}
#[derive(serde::Serialize, serde::Deserialize, Default, Clone, Copy)]
struct Voice {
    ops: [Operator; 2],
    feedback: [f32; 2],
    pitch: u8,
    control: u8,
    instrument: u8,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Opll {
    custom: [u8; 8],
    voices: [Voice; 6],
    select: u8,
    #[serde(skip, default = "empty_table")]
    sine: [f32; 1024],
    #[serde(skip, default = "empty_table")]
    attenuation: [f32; 512],
    #[serde(skip, default = "empty_table")]
    rates: [f32; 64],
    ticks: u32,
    divider: u8,
    output: f32,
}
fn empty_table<const N: usize>() -> [f32; N] {
    [0.0; N]
}

impl Default for Opll {
    fn default() -> Self {
        Self {
            custom: [0; 8],
            voices: Default::default(),
            select: 0,
            sine: std::array::from_fn(|i| (std::f32::consts::TAU * (i as f32 + 0.5) / 1024.).sin()),
            attenuation: std::array::from_fn(|i| 10f32.powf(-0.1875 * i as f32 / 20.)),
            rates: std::array::from_fn(|i| 0.00004 * 2f32.powf(i as f32 / 4.)),
            ticks: 0,
            divider: 0,
            output: 0.0,
        }
    }
}
impl Opll {
    fn write(&mut self, v: u8) {
        let i = (self.select & 15) as usize;
        match self.select {
            0..=7 => self.custom[i] = v,
            0x10..=0x15 => self.voices[i].pitch = v,
            0x20..=0x25 => {
                let ch = &mut self.voices[i];
                if (v ^ ch.control) & 16 != 0 {
                    if v & 16 != 0 {
                        ch.ops = [Operator {
                            phase: 0.,
                            db: 96.,
                            stage: Stage::Attack,
                        }; 2];
                        ch.feedback = [0.; 2];
                    } else {
                        ch.ops[1].stage = Stage::Release;
                    }
                }
                ch.control = v;
            }
            0x30..=0x35 => self.voices[i].instrument = v,
            _ => {}
        }
    }
    fn clock(&mut self) {
        self.divider += 1;
        if self.divider < 36 {
            return;
        }
        self.divider = 0;
        self.ticks = self.ticks.wrapping_add(1);
        let vibrato = self.sine[((self.ticks >> 3) & 1023) as usize] * 0.004;
        let tremolo = 2.4 * (1.0 + self.sine[((self.ticks / 13) & 1023) as usize]);
        let mut mix = 0.;
        for ch in &mut self.voices {
            if ch.ops[1].stage == Stage::Off {
                continue;
            }
            let instrument = (ch.instrument >> 4) as usize;
            let p = if instrument == 0 {
                self.custom
            } else {
                PATCH[instrument]
            };
            let block = (ch.control >> 1) & 7;
            let fnum = u16::from(ch.pitch) + (u16::from(ch.control & 1) << 8);
            let step = f32::from(fnum) * f32::from(1u16 << block) / 524288.;
            let key = (block << 1) | (ch.control & 1);
            let feedback = p[3] & 7;
            let mut fm = if feedback == 0 {
                0.0
            } else {
                (ch.feedback[0] + ch.feedback[1]) * (1u16 << feedback) as f32 / 512.0
            };
            for i in 0..2 {
                let op = &mut ch.ops[i];
                let flags = p[i];
                let rates = p[4 + i];
                let sustain = p[6 + i];
                let rate = match op.stage {
                    Stage::Attack => rates >> 4,
                    Stage::Decay => rates & 15,
                    Stage::Sustain if flags & 32 == 0 => sustain & 15,
                    Stage::Release if ch.control & 32 != 0 => 5,
                    Stage::Release if flags & 32 == 0 => 7,
                    Stage::Release => sustain & 15,
                    _ => 0,
                };
                let scale = if flags & 16 != 0 { key } else { key >> 2 };
                let delta = if rate == 0 {
                    0.
                } else {
                    self.rates[usize::from((rate * 4 + scale).min(63))]
                };
                if op.stage == Stage::Attack {
                    op.db -= delta * (op.db + 1.) * 0.8;
                    if op.db <= 0. || rate == 15 {
                        op.db = 0.;
                        op.stage = Stage::Decay;
                    }
                } else {
                    op.db = (op.db + delta).min(96.);
                    if op.stage == Stage::Decay && op.db >= f32::from(sustain >> 4) * 3. {
                        op.stage = Stage::Sustain;
                    }
                    if op.db >= 96. {
                        op.stage = Stage::Off;
                    }
                }
                op.phase = (op.phase
                    + step
                        * MULT[(flags & 15) as usize]
                        * if flags & 64 != 0 { 1. + vibrato } else { 1. })
                .fract();
                let index = (((op.phase + fm) * 1024.) as i32 & 1023) as usize;
                let mut wave = self.sine[index];
                if p[3] & (8 << i) != 0 {
                    wave = wave.max(0.);
                }
                let level = if i == 0 {
                    (p[2] & 63) as f32 * 0.75
                } else {
                    (ch.instrument & 15) as f32 * 3.
                };
                let ksl = p[2 + i] >> 6;
                let key_loss = if ksl == 0 {
                    0.
                } else {
                    ((block as f32 - 1.) * 6. + fnum as f32 * (6. / 512.) - 18.).max(0.)
                        / (1 << (3 - ksl)) as f32
                };
                let db = op.db + level + key_loss + if flags & 128 != 0 { tremolo } else { 0. };
                let sample = if db >= 96. {
                    0.
                } else {
                    wave * self.attenuation[((db / 0.1875) as usize).min(511)]
                };
                if i == 0 {
                    ch.feedback = [sample, ch.feedback[0]];
                    fm = sample * 1.25;
                } else {
                    mix += sample;
                }
            }
        }
        // A full carrier's peak-to-peak swing is about one full APU pulse.
        self.output = mix * 0.085;
    }
}
#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Vrc7 {
    base: CartBase,
    irq: VrcIrq,
    opll: Opll,
    reset_audio: bool,
}
impl Vrc7 {
    fn restore_resources(&mut self, live: &mut Self) -> Result<(), String> {
        self.irq.validate()?;
        // Six carriers at full level reach 0.51.
        if self.opll.divider >= 36 || !self.opll.output.is_finite() || self.opll.output.abs() > 1.0
            || self.opll.voices.iter().any(|v| {
                v.feedback.iter().any(|f| !f.is_finite())
                    || v.ops.iter().any(|op| !op.phase.is_finite() || !op.db.is_finite())
            })
        {
            return Err("Invalid VRC7 sound state".into());
        }
        self.opll.sine = live.opll.sine;
        self.opll.attenuation = live.opll.attenuation;
        self.opll.rates = live.opll.rates;
        Ok(())
    }

    pub fn new(info: &RomInfo) -> Self {
        let mut base = CartBase::new(info);
        base.set_prg_8k(3, -1);
        base.prg_ram_enabled = false;
        Self {
            base,
            irq: Default::default(),
            opll: Default::default(),
            reset_audio: false,
        }
    }
}
impl Mapper for Vrc7 {
    crate::mapper::impl_mapper_state!(restore_resources);

    fn name(&self) -> &'static str {
        "VRC7"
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
    fn cpu_write(&mut self, addr: u16, v: u8) {
        let mask = match self.base.submapper {
            1 => 8,
            2 => 16,
            _ => 24,
        };
        let port = usize::from(addr & mask != 0);
        match addr >> 12 {
            6 | 7 => self.base.write_prg_ram(addr, v),
            8 => self.base.set_prg_8k(port, (v & 63) as isize),
            9 if port == 0 => self.base.set_prg_8k(2, (v & 63) as isize),
            9 if !self.reset_audio && self.base.submapper != 1 => {
                if addr & 32 == 0 {
                    self.opll.select = v;
                } else {
                    self.opll.write(v);
                }
            }
            10..=13 => self
                .base
                .set_chr_1k(((addr as usize >> 12) - 10) * 2 + port, v as isize),
            14 if port == 0 => {
                self.base.set_mirroring(mirroring(v));
                self.base.prg_ram_enabled = v & 128 != 0;
                self.reset_audio = v & 64 != 0;
                if self.reset_audio {
                    self.opll = Opll::default();
                }
            }
            14 => self.irq.latch = v,
            15 if port == 0 => self.irq.control(v),
            15 => self.irq.acknowledge(),
            _ => {}
        }
    }
    fn cpu_clock(&mut self) {
        self.irq.clock();
        if !self.reset_audio && self.base.submapper != 1 {
            self.opll.clock();
        }
    }
    fn audio_output(&self) -> f32 {
        self.opll.output
    }
    fn irq(&self) -> bool {
        self.irq.pending
    }
    fn reset(&mut self, _: bool) {
        self.irq = Default::default();
        self.opll = Default::default();
    }
}

#[test]
fn restore_rejects_invalid_opll_clock_and_samples() {
    use crate::mapper::rejects;
    let mut m = Vrc7::new(&super::tests::info(85, 0, 2, 1));
    rejects(&mut m, |s| s.opll.divider = 255);
    rejects(&mut m, |s| s.opll.output = f32::NAN);
    rejects(&mut m, |s| s.opll.output = 1e30);
}
