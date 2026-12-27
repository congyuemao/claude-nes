//! MMC1B (SxROM). The active CHR register also drives the extra address pins on SO/SU/SXROM.
use super::mmc_mirroring;
use crate::{CartBase, Mapper, RomInfo};

/// NES-EVENT switches A through D in bits 0 through 3 (1 = closed).
/// All open gives 0x2000_0000 M2 cycles, about five minutes on NTSC.
pub const NWC_DIP_SWITCHES: u8 = 0;

#[derive(serde::Serialize, serde::Deserialize, Default)]
struct EventTimer {
    running: bool,
    unlocked: bool,
    cycles: u32,
}

impl EventTimer {
    const LIMIT: u32 = 0x2000_0000 | ((NWC_DIP_SWITCHES as u32 & 15) << 25);

    fn set_reset(&mut self, reset: bool) {
        if reset {
            self.unlocked |= self.running;
            self.cycles = 0;
        }
        self.running = !reset;
    }

    fn clock(&mut self) {
        if self.running && self.cycles < Self::LIMIT {
            self.cycles += 1;
        }
    }
}

/// SUROM/SXROM select the upper 256 KiB with CHR bit 4. Only 512 KiB images use
/// that wiring: sizes between 256 and 512 KiB exist only as expanded hacks
/// (e.g. 256 + 32 KiB translations), which expect the physically last 16 KiB
/// bank fixed at $C000.
const SUROM_PRG: usize = 0x80000;

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Mmc1 {
    base: CartBase,
    shift: u8,
    control: u8,
    chr: [u8; 2],
    prg: u8,
    ppu_a12: bool,
    // Number of M2 boundaries until another serial data write is allowed.
    inhibit: u8,
    chr_controls_cpu: bool,
    snrom: bool,
    event: Option<EventTimer>,
    /// The MMC1B's `$E000` bit 4 switches PRG RAM off, to protect battery
    /// saves; the earlier MMC1A has no such switch, and some of its games
    /// write the bit set. iNES 1.0 cannot name the revision, so there the
    /// switch is honoured only if the header mentions a battery, unless the
    /// board is known to have an MMC1A.
    #[serde(skip)]
    ram_switch: bool,
}

impl Mmc1 {
    pub(super) fn new(info: &RomInfo) -> Self {
        let event = info.mapper == 105;
        let mut base = CartBase::new(info);
        if event {
            base.prg_ram.resize(0x2000, 0);
        }
        let snrom = !event
            && base.chr.len() == 0x2000
            && base.prg_ram.len() == 0x2000
            && base.prg_rom.len() <= 0x40000
            && info.submapper != 5;
        let chr_controls_cpu =
            event || snrom || base.prg_ram.len() > 0x2000 || base.prg_rom.len() >= SUROM_PRG;
        let mut board = Self {
            base,
            shift: 0x10,
            control: 0x0c,
            chr: [if event { 0x10 } else { 0 }; 2],
            prg: 0,
            ppu_a12: false,
            inhibit: 0,
            chr_controls_cpu,
            snrom,
            event: event.then(EventTimer::default),
            ram_switch: (info.nes2 || info.header_names_battery()) && !crate::db::is_mmc1a(info),
        };
        board.sync();
        board
    }

    fn sync_cpu(&mut self) {
        let pins = self.chr[usize::from(self.control & 0x10 != 0 && self.ppu_a12)];
        if let Some(timer) = &mut self.event {
            timer.set_reset(pins & 0x10 != 0);
            self.base.prg_ram_enabled = self.prg & 0x10 == 0;
            if !timer.unlocked {
                self.base.set_prg_32k(0);
            } else if pins & 8 == 0 {
                self.base.set_prg_32k(((pins >> 1) & 3) as isize);
            } else {
                self.map_prg(8, 7, 15);
            }
            return;
        }
        let outer = if self.base.prg_rom.len() >= SUROM_PRG {
            pins & 0x10
        } else {
            0
        };
        if self.base.submapper == 5 {
            self.base.set_prg_32k(0);
        } else {
            let last = if self.base.prg_rom.len() >= SUROM_PRG {
                (outer | 15) as isize
            } else {
                -1
            };
            self.map_prg(outer, 15, last);
        }
        let ram_bank = if self.base.prg_ram.len() > 0x4000 {
            (pins >> 2) & 3 // SXROM
        } else if !self.base.chr_is_ram && self.base.chr.len() > 0x2000 {
            (pins >> 4) & 1 // SZROM: the lines below select CHR ROM
        } else {
            (pins >> 3) & 1 // SOROM
        };
        self.base.set_prg_ram_8k(ram_bank as usize);
        let switch_off = self.prg & 0x10 != 0 && self.ram_switch;
        self.base.prg_ram_enabled = !switch_off && !(self.snrom && pins & 0x10 != 0);
    }

    /// On SNROM, SOROM, SUROM and SXROM the upper CHR address lines select PRG
    /// ROM and RAM. With 4 KiB CHR banks they follow PPU A12, which makes a
    /// difference if the two bank numbers differ there. Games avoid that.
    fn fetches_steer_cpu(&self) -> bool {
        let upper_lines_differ = (self.chr[0] ^ self.chr[1]) & 0x1c != 0;
        self.chr_controls_cpu && (self.event.is_some() || self.control & 0x10 != 0 && upper_lines_differ)
    }

    fn keep_wiring(&mut self, live: &Self) -> Result<(), String> {
        if self.event.is_some() != live.event.is_some() {
            return Err("NES-EVENT timer configuration differs".into());
        }
        self.ram_switch = live.ram_switch;
        self.chr_controls_cpu = live.chr_controls_cpu;
        self.snrom = live.snrom;
        Ok(())
    }

    fn map_prg(&mut self, first: u8, mask: u8, last: isize) {
        let bank = (first | (self.prg & mask)) as isize;
        match (self.control >> 2) & 3 {
            0 | 1 => self.base.set_prg_32k(bank >> 1),
            2 => {
                self.base.set_prg_16k(0, first as isize);
                self.base.set_prg_16k(1, bank);
            }
            _ => {
                self.base.set_prg_16k(0, bank);
                self.base.set_prg_16k(1, last);
            }
        }
    }

    fn sync(&mut self) {
        self.sync_cpu();
        self.base.set_mirroring(mmc_mirroring(self.control));
        if self.event.is_some() {
            // The CHR address outputs feed the timer and PRG chips. CHR RAM is fixed.
            self.base.set_chr_8k(0);
        } else if self.control & 0x10 == 0 {
            self.base.set_chr_8k((self.chr[0] >> 1) as isize);
        } else {
            self.base.set_chr_4k(0, self.chr[0] as isize);
            self.base.set_chr_4k(1, self.chr[1] as isize);
        }
    }
}

/// PRG RAM as players up to v0.4.0 had it, spread over the `size` that the
/// board has. They gave SOROM, SZROM and SXROM games the RAM of the header: one
/// bank, which answered in place of every other, or on SXROM two, chosen by the
/// upper one of its two select lines. So each bank answers for its neighbours.
fn all_banks(ram: &[u8], size: usize) -> Vec<u8> {
    ram.chunks(0x2000).flat_map(|bank| bank.repeat(size / ram.len())).collect()
}

impl Mapper for Mmc1 {
    fn save_state(&self) -> Vec<u8> {
        crate::mapper::encode(self, &self.base)
    }

    fn load_state(&mut self, data: &[u8]) -> Result<(), String> {
        let (mut saved, chr_ram): (Self, _) = crate::mapper::decode(data)?;
        let fewer_banks = matches!(saved.base.prg_ram.len(), 0x2000 | 0x4000)
            && self.base.prg_ram.len() > saved.base.prg_ram.len();
        if fewer_banks {
            saved.base.prg_ram = all_banks(&saved.base.prg_ram, self.base.prg_ram.len());
        }
        saved.base.extend_nametables(&self.base);
        saved.base.check_memory(&self.base, &chr_ram)?;
        saved.keep_wiring(self)?;
        saved.base.attach_memory(&mut self.base, chr_ram);
        *self = saved;
        if fewer_banks {
            self.sync_cpu();
        }
        Ok(())
    }

    /// A save of 8 or 16 KiB for SXROM's 32 comes from a player with fewer
    /// banks. It must look the same through all of them.
    fn load_battery_ram(&mut self, data: &[u8]) -> crate::BatteryFit {
        let base = &mut self.base;
        let sxrom = base.battery && base.battery_len == 0x8000 && base.prg_ram.len() == 0x8000;
        if sxrom && matches!(data.len(), 0x2000 | 0x4000) {
            base.prg_ram.copy_from_slice(&all_banks(data, 0x8000));
            return crate::BatteryFit::Partial;
        }
        crate::mapper::copy_battery_range(base, data)
    }

    fn base(&self) -> &CartBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut CartBase {
        &mut self.base
    }
    fn hooks(&self) -> crate::Hooks {
        crate::Hooks {
            audio: false,
            // Only the NES-EVENT board (mapper 105) has a timer.
            irq: self.event.is_some(),
            ppu: if self.fetches_steer_cpu() { crate::PpuSync::Strict } else { crate::PpuSync::Loose },
            ..crate::Hooks::ALL
        }
    }
    fn name(&self) -> &'static str {
        if self.event.is_some() {
            "NES-EVENT"
        } else {
            "MMC1"
        }
    }

    fn cpu_write(&mut self, addr: u16, value: u8) {
        let inhibited = self.inhibit != 0;
        self.inhibit = 2;
        if addr < 0x8000 {
            if addr >= 0x6000 {
                self.base.write_prg_ram(addr, value);
            }
            return;
        }
        if value & 0x80 != 0 {
            // Reset is asynchronous to the serial data write inhibit (Shinsenden).
            self.shift = 0x10;
            self.control |= 0x0c;
            self.sync();
        } else if !inhibited {
            let complete = self.shift & 1 != 0;
            self.shift = (self.shift >> 1) | ((value & 1) << 4);
            if complete {
                match (addr >> 13) & 3 {
                    0 => self.control = self.shift,
                    1 => self.chr[0] = self.shift,
                    2 => self.chr[1] = self.shift,
                    _ => self.prg = self.shift,
                }
                self.shift = 0x10;
                self.sync();
            }
        }
    }

    fn snoop_cpu_write(&mut self, _addr: u16, _value: u8) {
        self.inhibit = 2;
    }

    fn cpu_clock(&mut self) {
        self.inhibit = self.inhibit.saturating_sub(1);
        if let Some(timer) = &mut self.event {
            timer.clock();
        }
    }

    fn irq(&self) -> bool {
        self.event
            .as_ref()
            .is_some_and(|timer| timer.cycles == EventTimer::LIMIT)
    }

    fn ppu_bus_address(&mut self, addr: u16) {
        let a12 = addr & 0x1000 != 0;
        if self.ppu_a12 != a12 {
            self.ppu_a12 = a12;
            if self.chr_controls_cpu && self.control & 0x10 != 0 {
                self.sync_cpu();
            }
        }
    }

    fn reset(&mut self, soft: bool) {
        // The console's reset button is not wired to the MMC1. Software resets
        // the serial port with D7. Power-on selects a bootable fixed upper bank.
        if !soft || self.event.is_some() {
            self.control = 0x0c;
            self.chr = [if self.event.is_some() { 0x10 } else { 0 }; 2];
            if let Some(timer) = &mut self.event {
                *timer = EventTimer::default();
            }
            self.prg = 0;
            self.shift = 0x10;
            self.ppu_a12 = false;
            self.inhibit = 0;
            self.sync();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mappers::tests::{info, write_mmc1};

    #[test]
    fn nwc_irq_asserts_at_the_dip_deadline_and_clears_on_timer_reset() {
        let mut cart = Mmc1::new(&info(105, 0, 16, 0));
        write_mmc1(&mut cart, 0xa000, 0);
        cart.cpu_clock();
        assert_eq!(cart.event.as_ref().unwrap().cycles, 1);
        // Skip the first five minutes. Exercise the actual M2 clock, IRQ line
        // and serial reset for the cycles on either side of the threshold.
        assert_eq!(EventTimer::LIMIT, 0x2000_0000);
        cart.event.as_mut().unwrap().cycles = EventTimer::LIMIT - 2;
        cart.cpu_clock();
        assert!(!cart.irq());
        cart.cpu_clock();
        assert!(cart.irq());
        cart.cpu_clock();
        assert!(cart.irq());
        write_mmc1(&mut cart, 0xa000, 0x10);
        cart.cpu_clock();
        assert!(!cart.irq());
        assert_eq!(cart.event.as_ref().unwrap().cycles, 0);
        write_mmc1(&mut cart, 0xa000, 0);
        cart.cpu_clock();
        assert_eq!(cart.event.as_ref().unwrap().cycles, 1);
    }
}
