#[derive(serde::Serialize, serde::Deserialize, Default)]
struct Pulse {
    control: u8,
    period: u16,
    timer: u16,
    phase: u8,
    length: u8,
    enabled: bool,
    restart: bool,
    envelope: u8,
    divider: u8,
}
impl Pulse {
    fn write(&mut self, port: u16, value: u8) {
        const LENGTH: [u8; 32] = [
            10, 254, 20, 2, 40, 4, 80, 6, 160, 8, 60, 10, 14, 12, 26, 14, 12, 16, 24, 18, 48, 20,
            96, 22, 192, 24, 72, 26, 16, 28, 32, 30,
        ];
        match port {
            0 => self.control = value,
            2 => self.period = (self.period & 0x700) | u16::from(value),
            3 => {
                self.period = (self.period & 255) | (u16::from(value & 7) << 8);
                if self.enabled {
                    self.length = LENGTH[(value >> 3) as usize];
                }
                self.phase = 0;
                self.restart = true;
            }
            _ => {}
        }
    }
    fn frame(&mut self) {
        if self.control & 32 == 0 {
            self.length = self.length.saturating_sub(1);
        }
        if self.restart {
            self.restart = false;
            self.envelope = 15;
            self.divider = self.control & 15;
        } else if self.divider == 0 {
            self.divider = self.control & 15;
            if self.envelope > 0 {
                self.envelope -= 1;
            } else if self.control & 32 != 0 {
                self.envelope = 15;
            }
        } else {
            self.divider -= 1;
        }
    }
    fn clock(&mut self) {
        if self.timer == 0 {
            self.timer = self.period * 2 + 1;
            self.phase = (self.phase + 1) & 7;
        } else {
            self.timer -= 1;
        }
    }
    fn level(&self) -> u8 {
        let duty = [0x02u8, 0x06, 0x1e, 0xf9][(self.control >> 6) as usize];
        if self.length == 0 || duty & (1 << self.phase) == 0 {
            return 0;
        }
        if self.control & 16 != 0 {
            self.control & 15
        } else {
            self.envelope
        }
    }
}
#[derive(serde::Serialize, serde::Deserialize, Default)]
pub(super) struct Audio {
    pulse: [Pulse; 2],
    ticks: u16,
    pcm: u8,
    control: u8,
    trip: bool,
}
impl Audio {
    pub(super) fn validate(&self) -> Result<(), String> {
        if self.ticks >= 7424 || self.pulse.iter().any(|p| {
            p.phase >= 8 || p.period > 0x7ff || p.envelope > 15 || p.divider > 15
        }) {
            return Err("Invalid MMC5 pulse state".into());
        }
        Ok(())
    }

    pub fn write(&mut self, addr: u16, v: u8) {
        match addr {
            0x5000..=0x5007 => self.pulse[(addr as usize >> 2) & 1].write(addr & 3, v),
            0x5010 => self.control = v,
            0x5011 if self.control & 1 == 0 => self.dac(v),
            0x5015 => {
                for (i, p) in self.pulse.iter_mut().enumerate() {
                    p.enabled = v & (1 << i) != 0;
                    if !p.enabled {
                        p.length = 0;
                    }
                }
            }
            _ => {}
        }
    }
    fn dac(&mut self, v: u8) {
        self.trip = v == 0;
        if v != 0 {
            self.pcm = v;
        }
    }
    pub fn rom_read(&mut self, v: u8) {
        if self.control & 1 != 0 {
            self.dac(v);
        }
    }
    pub fn status(&self, addr: u16, bus: u8) -> u8 {
        if addr == 0x5010 {
            (bus & 0x7e) | 1 | (u8::from(self.irq()) << 7)
        } else {
            (bus & 0xfc)
                | u8::from(self.pulse[0].length != 0)
                | (u8::from(self.pulse[1].length != 0) << 1)
        }
    }
    pub fn ack(&mut self) {
        self.trip = false;
    }
    pub fn irq(&self) -> bool {
        self.trip && self.control & 128 != 0
    }
    pub fn clock(&mut self) {
        self.ticks += 1;
        for p in &mut self.pulse {
            p.clock();
            if self.ticks == 7424 {
                p.frame();
            }
        }
        if self.ticks == 7424 {
            self.ticks = 0;
        }
    }
    pub fn output(&self) -> f32 {
        // Inverted cartridge output. Pulse peak matches a 2A03 pulse; PCM 127
        // is roughly a full APU DMC excursion, with one further bit of headroom.
        -(f32::from(self.pulse[0].level() + self.pulse[1].level()) * 0.01
            + f32::from(self.pcm) * (0.57 / 127.0))
    }
}

#[test]
fn invalid_phase_period_and_frame_clock_are_rejected() {
    let mut audio = Audio::default();
    audio.pulse[0].phase = 8;
    assert!(audio.validate().is_err());
    audio.pulse[0].phase = 0;
    audio.pulse[1].period = u16::MAX;
    assert!(audio.validate().is_err());
    audio.pulse[1].period = 0;
    audio.ticks = u16::MAX;
    assert!(audio.validate().is_err());
}
