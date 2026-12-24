//! Namco 129/163 and their reduced-function 175/340 relatives.
use crate::{CartBase, Mapper, Mirroring, NtSource, RomInfo};

#[derive(serde::Serialize, serde::Deserialize, PartialEq)]
enum Chip {
    N163,
    N175,
    N340,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Namco {
    base: CartBase,
    chip: Chip,
    external: usize,
    port: u8,
    protect: u8,
    counter: u16,
    counting: bool,
    pending: bool,
    chr: [u8; 8],
    chr_disable: u8,
    mute: bool,
    divider: u8,
    voice: usize,
    samples: [i16; 8],
    gain: f32,
}
impl Namco {
    fn restore(&mut self, live: &Self) -> Result<(), String> {
        if self.chip != live.chip || self.external != live.external
            || self.voice >= self.samples.len() || self.divider >= 15
            || self.samples.iter().any(|v| !(-120..=105).contains(v))
        {
            return Err("Invalid Namco RAM or sound state".into());
        }
        // Part of the board, like the wiring.
        self.gain = live.gain;
        Ok(())
    }

    pub fn new(info: &RomInfo) -> Self {
        let chip = match (info.mapper, info.submapper) {
            (19, _) => Chip::N163,
            (_, 1) => Chip::N175,
            (_, 0) if info.battery || (info.nes2 && info.total_prg_ram() != 0) => Chip::N175,
            _ => Chip::N340,
        };
        let mut base = CartBase::new(info);
        base.set_prg_8k(3, -1);
        let external = if chip == Chip::N163
            && (info.submapper == 1 || info.declared_prg_ram() <= 128 && info.trainer.is_none())
        {
            0
        } else {
            base.prg_ram.len()
        };
        // Keep the chip RAM contiguous with WRAM so the existing battery API
        // also saves the battery-backed 128-byte chip on boards with no WRAM.
        if chip == Chip::N163 {
            base.prg_ram.resize(external + 128, 0);
            // Save WRAM and the chip's internal RAM together.
            base.battery_offset = 0;
            base.battery_len = if base.battery { base.prg_ram.len() } else { 0 };
        }
        base.prg_ram_enabled = chip == Chip::N163 && external != 0;
        // Peak-to-peak in one-voice mode, relative to one full 2A03 pulse.
        // Submapper 0 uses the middle resistor value; 1/2 lack an audio path.
        let db = match info.submapper {
            3 => 12.0,
            5 => 18.75,
            _ => 16.5,
        };
        let gain = if matches!(info.submapper, 1 | 2) {
            0.0
        } else {
            0.15 * 10f32.powf(db / 20.0) / 225.0
        };
        Self {
            base,
            chip,
            external,
            port: 0,
            protect: 0,
            counter: 0,
            counting: false,
            pending: false,
            chr: std::array::from_fn(|i| i as u8),
            chr_disable: 0,
            mute: false,
            divider: 0,
            voice: 7,
            samples: [0; 8],
            gain,
        }
    }
    fn increment(&mut self) {
        if self.port & 128 != 0 {
            self.port = self.port.saturating_add(1);
        }
    }
    fn read(&self, addr: u16, bus: u8) -> u8 {
        match addr >> 11 {
            9 if self.chip == Chip::N163 => {
                self.base.prg_ram[self.external + usize::from(self.port & 127)]
            }
            10 if self.chip == Chip::N163 => self.counter as u8,
            11 if self.chip == Chip::N163 => {
                (self.counter >> 8) as u8 | (u8::from(self.counting) << 7)
            }
            12..=15 if self.base.prg_ram_enabled && self.external != 0 => {
                self.base.prg_ram[(addr as usize & 8191) % self.external]
            }
            16..=31 => self.base.read_prg(addr),
            _ => bus,
        }
    }
    fn ciram_offset(&self, addr: u16) -> Option<usize> {
        if self.chip != Chip::N163 || addr >= 0x2000 {
            return None;
        }
        let bank = self.chr[addr as usize >> 10];
        (bank >= 0xe0 && self.chr_disable & (0x40 << (addr >> 12)) == 0)
            .then_some((bank as usize & 1) * 1024 + (addr as usize & 1023))
    }
    fn sound_clock(&mut self) {
        let ram = &mut self.base.prg_ram[self.external..];
        let first = 7 - ((ram[127] >> 4) & 7) as usize;
        let voice = self.voice.max(first);
        let r = 0x40 + voice * 8;
        let freq = u32::from_le_bytes([ram[r], ram[r + 2], ram[r + 4] & 3, 0]);
        let phase = u32::from_le_bytes([ram[r + 1], ram[r + 3], ram[r + 5], 0]);
        let length = 256 - u32::from(ram[r + 4] & 0xfc);
        let phase = (phase + freq) % (length << 16);
        let [lo, mid, hi, _] = phase.to_le_bytes();
        (ram[r + 1], ram[r + 3], ram[r + 5]) = (lo, mid, hi);
        let address = ram[r + 6].wrapping_add(hi);
        let sample = (ram[(address >> 1) as usize] >> ((address & 1) * 4)) & 15;
        self.samples[voice] = (i16::from(sample) - 8) * i16::from(ram[r + 7] & 15);
        self.voice = if voice == first { 7 } else { voice - 1 };
    }
}
impl Mapper for Namco {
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
        match self.chip {
            Chip::N163 => "Namco 163",
            Chip::N175 => "Namco 175",
            Chip::N340 => "Namco 340",
        }
    }
    fn cpu_peek(&self, addr: u16) -> u8 {
        self.read(addr, 0)
    }
    fn cpu_read(&mut self, addr: u16, bus: u8) -> u8 {
        let result = self.read(addr, bus);
        if self.chip == Chip::N163 && addr >> 11 == 9 {
            self.increment();
        }
        result
    }
    fn cpu_write(&mut self, addr: u16, v: u8) {
        let n163 = self.chip == Chip::N163;
        match addr >> 11 {
            9 if n163 => {
                self.base.prg_ram[self.external + usize::from(self.port & 127)] = v;
                self.increment();
            }
            10 if n163 => {
                self.counter = (self.counter & 0x7f00) | v as u16;
                self.pending = false;
            }
            11 if n163 => {
                self.counter = (self.counter & 255) | (u16::from(v & 127) << 8);
                self.counting = v & 128 != 0;
                self.pending = false;
            }
            12..=15 if self.base.prg_ram_enabled && self.external != 0 => {
                let unlocked =
                    self.protect >> 4 == 4 && self.protect & (1 << ((addr >> 11) & 3)) == 0;
                if !n163 || unlocked {
                    self.base.prg_ram[(addr as usize & 8191) % self.external] = v;
                }
            }
            16..=23 => {
                let slot = (addr as usize >> 11) & 7;
                self.chr[slot] = v;
                self.base.set_chr_1k(slot, v as isize);
            }
            24..=27 if n163 => {
                let source = if v >= 0xe0 {
                    NtSource::Ciram(v & 1)
                } else {
                    NtSource::Chr(v as u32)
                };
                self.base.set_nametable((addr as usize >> 11) & 3, source);
            }
            24 if self.chip == Chip::N175 => self.base.prg_ram_enabled = v & 1 != 0,
            28..=30 => {
                let slot = (addr as usize >> 11) - 28;
                self.base.set_prg_8k(slot, (v & 63) as isize);
                if slot == 0 {
                    self.mute = v & 64 != 0;
                    if self.chip == Chip::N340 {
                        self.base.set_mirroring(
                            [
                                Mirroring::SingleScreenA,
                                Mirroring::Vertical,
                                Mirroring::SingleScreenB,
                                Mirroring::Horizontal,
                            ][(v >> 6) as usize],
                        );
                    }
                } else if slot == 1 {
                    self.chr_disable = v;
                }
            }
            31 if n163 => {
                self.port = v;
                self.protect = v;
            }
            _ => {}
        }
    }
    fn ppu_peek(&self, addr: u16) -> u8 {
        self.ciram_offset(addr)
            .map_or_else(|| self.base.ppu_read(addr), |i| self.base.ciram[i])
    }
    fn ppu_read(&mut self, addr: u16) -> u8 {
        self.ppu_peek(addr)
    }
    fn ppu_write(&mut self, addr: u16, v: u8) {
        if let Some(i) = self.ciram_offset(addr) {
            self.base.ciram[i] = v;
        } else {
            self.base.ppu_write(addr, v);
        }
    }
    fn cpu_clock(&mut self) {
        if self.chip != Chip::N163 {
            return;
        }
        if self.counting && self.counter < 0x7fff {
            self.counter += 1;
            if self.counter == 0x7fff {
                self.pending = true;
            }
        }
        if self.mute {
            return;
        }
        self.divider += 1;
        if self.divider == 15 {
            self.divider = 0;
            self.sound_clock();
        }
    }
    fn irq(&self) -> bool {
        self.pending
    }
    fn audio_output(&self) -> f32 {
        if self.chip != Chip::N163 || self.mute || self.gain == 0.0 {
            return 0.0;
        }
        let voices = usize::from((self.base.prg_ram[self.external + 127] >> 4) & 7) + 1;
        self.samples[8 - voices..].iter().sum::<i16>() as f32 * self.gain / voices as f32
    }
    fn reset(&mut self, _: bool) {
        self.counting = false;
        self.pending = false;
    }
}

#[test]
fn restore_rejects_invalid_voice_and_internal_ram_start() {
    use crate::mapper::rejects;
    let mut m = Namco::new(&super::tests::info(19, 0, 2, 1));
    rejects(&mut m, |s| s.voice = 8);
    rejects(&mut m, |s| s.external = usize::MAX);
    rejects(&mut m, |s| s.divider = 15);
    rejects(&mut m, |s| s.samples[3] = i16::MAX);
}

#[test]
fn a_state_cannot_change_the_loudness_of_the_board() {
    let mut m = Namco::new(&super::tests::info(19, 3, 2, 1));
    let (good, gain) = (m.save_state(), m.gain);
    m.gain = f32::MAX;
    let loud = m.save_state();
    m.load_state(&good).unwrap();
    m.gain = gain;
    m.load_state(&loud).unwrap();
    assert_eq!(m.gain, gain);
}
