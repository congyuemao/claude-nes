//! iNES mapper 188: Bandai Karaoke Studio. The base unit holds 128 KiB of
//! PRG ROM; a song cartridge plugged into it adds up to 128 KiB more. Writes
//! to `$8000-$FFFF` pick the 16 KiB bank at `$8000`: bit 4 set selects the
//! base unit's ROM, clear the song cartridge's. `$C000` is fixed to the base
//! unit's last bank. Reads at `$6000-$7FFF` return the microphone: bits 0-1
//! are its A/B buttons (0 = pressed), bit 2 the voice detector. Following
//! FCEUX (`karaoke.cpp`): buttons released, no voice, and latch 0 showing the
//! first song-cartridge bank, or the base unit's last bank if there is none.
use crate::{CartBase, Mapper, RomInfo};

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Karaoke {
    base: CartBase,
    latch: u8,
}

impl Karaoke {
    pub fn new(info: &RomInfo) -> Self {
        let mut base = CartBase::new(info);
        base.prg_ram_enabled = false;
        base.set_prg_16k(1, 7);
        let mut board = Karaoke { base, latch: 0 };
        board.sync();
        board
    }

    fn sync(&mut self) {
        let song_cartridge = self.base.prg_rom.len() > 0x20000;
        let bank = match self.latch {
            0 if song_cartridge => 8,
            0 => 7,
            v if v & 0x10 != 0 => v & 7,
            v => (v & 7) | 8,
        };
        self.base.set_prg_16k(0, isize::from(bank));
    }
}

impl Mapper for Karaoke {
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
        "Bandai Karaoke Studio"
    }

    fn cpu_read(&mut self, addr: u16, open_bus: u8) -> u8 {
        if (0x6000..0x8000).contains(&addr) {
            3
        } else {
            self.base.cpu_read(addr, open_bus)
        }
    }

    fn cpu_write(&mut self, addr: u16, value: u8) {
        if addr >= 0x8000 {
            self.latch = value;
            self.sync();
        }
    }

    fn reset(&mut self, soft: bool) {
        if !soft {
            self.latch = 0;
            self.sync();
        }
    }
}
