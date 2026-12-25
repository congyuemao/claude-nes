//! Save states: CNES, little-endian version and ROM CRC, followed by a bincode
//! payload (machine, mapper bytes, optional audio history), the framebuffer's
//! NTSC line phases, and CRC32 of the preceding payload.
//!
//! Version 4 adds the resampler tail. Version 3 used the original audio layout.
//! Version 2 (before the line phases were saved) still loads: the phases are
//! then reconstructed from the PPU's state.

use bincode::Options;

use super::timing::half_cycle_clocks;
use super::{MachineState, Nes};
use crate::apu::{AudioHistory, AudioResampler, LegacyAudioHistory};

const STATE_VERSION: u32 = 4;

fn checksum(bytes: &[u8]) -> u32 {
    let mut crc = nes_cart::rom::Crc32::new();
    crc.update(bytes);
    crc.finish()
}

impl MachineState {
    /// The checksum catches accidents, but a state may also come from someone
    /// else. Refuse values that the running console could never have and that
    /// would send it out of bounds or into an endless loop.
    fn check(&self) -> Result<(), &'static str> {
        let clocks = (self.start_clocks, self.end_clocks, self.ppu_offset);
        if clocks != half_cycle_clocks(self.region) {
            return Err("CPU clock");
        }
        // Counts from power-on, with room to go on for thousands of years.
        if !(0..i64::MAX / 2).contains(&self.master_clock) || self.ppu.frame_count > u64::MAX / 2 {
            return Err("time since power-on");
        }
        // The PPU stays within a cycle of the CPU, or a little ahead after a
        // $2002 read.
        let behind = self.master_clock.checked_sub(self.ppu.master_clock);
        if !behind.is_some_and(|clocks| (-64..=64).contains(&clocks)) {
            return Err("PPU clock");
        }
        self.ppu.check(self.region)?;
        self.apu.check(self.region)
    }
}

impl Nes {
    pub fn save_state(&self) -> Vec<u8> {
        let mut data = Vec::new();
        data.extend_from_slice(b"CNES");
        data.extend_from_slice(&STATE_VERSION.to_le_bytes());
        data.extend_from_slice(&self.rom_crc32.to_le_bytes());
        let mapper = self.cart.save_state();
        let audio = self.resampler.as_ref().map(AudioResampler::history);
        bincode::serialize_into(&mut data, &(self.machine_ref(), mapper, audio))
            .expect("serialize NES");
        data.extend_from_slice(self.ppu.ntsc_line_phases());
        data.extend_from_slice(&checksum(&data[12..]).to_le_bytes());
        data
    }

    pub fn load_state(&mut self, data: &[u8]) -> Result<(), String> {
        if data.len() < 12 || &data[..4] != b"CNES" {
            return Err("Invalid CNES save-state header".into());
        }
        let version = u32::from_le_bytes(data[4..8].try_into().unwrap());
        if !(2..=STATE_VERSION).contains(&version) {
            return Err(format!(
                "Unsupported save-state version {version} (expected 2..={STATE_VERSION})"
            ));
        }
        let crc = u32::from_le_bytes(data[8..12].try_into().unwrap());
        if crc != self.rom_crc32 && Some(crc) != self.twin_crc32 {
            return Err(format!(
                "State belongs to a different ROM ({crc:08X}, expected {:08X})",
                self.rom_crc32
            ));
        }
        let body = &data[12..];
        let end = body.len().checked_sub(4).ok_or("Truncated save state")?;
        let (payload, trailer) = body.split_at(end);
        if trailer != checksum(payload).to_le_bytes() {
            return Err("Save-state checksum mismatch or truncated payload".into());
        }

        let (payload, phases) = if version == 2 {
            (payload, None)
        } else {
            let end = payload.len().checked_sub(crate::HEIGHT).ok_or("Truncated NTSC line phases")?;
            let (machine, phases) = payload.split_at(end);
            if phases.iter().any(|&phase| phase >= 12) {
                return Err("Invalid NTSC line phase".into());
            }
            (machine, Some(phases))
        };
        let options = bincode::DefaultOptions::new()
            .with_fixint_encoding()
            .with_limit(payload.len() as u64);
        let invalid = |e| format!("Invalid save-state payload: {e}");
        let (mut machine, mapper, audio): (MachineState, &[u8], Option<AudioHistory>) = if version < 4 {
            let (machine, mapper, old): (MachineState, &[u8], Option<LegacyAudioHistory>) =
                options.deserialize(payload).map_err(invalid)?;
            (machine, mapper, old.map(AudioHistory::from))
        } else {
            options.deserialize(payload).map_err(invalid)?
        };
        if machine.mapper_id != self.mapper_id
            || machine.submapper != self.submapper
            || machine.ram.len() != 0x800
            || machine.ppu.frame_buffer().len() != crate::WIDTH * crate::HEIGHT
        {
            return Err("Incompatible console memory or mapper configuration".into());
        }
        self.adopt_ports(&mut machine.peripherals)?;
        self.keep_keyboard(&mut machine.peripherals[1]);
        machine.ppu.model = self.ppu.model;
        machine.check().map_err(|what| format!("Damaged save state: {what}"))?;
        machine.ppu.label_picture();
        if let Some(phases) = phases {
            machine.ppu.line_phases.copy_from_slice(phases);
        } else {
            machine.ppu.recover_v2_line_phases();
        }
        machine.ppu.guess_previous_line_phases();
        // The mapper also decodes into a temporary. Nothing after this call can fail.
        self.cart.load_state(mapper)?;
        if let Some(r) = &mut self.resampler {
            r.restore_history(machine.region.cpu_hz(), audio);
        }
        self.disk_trial = None;
        self.install_machine(machine);
        self.choose_ppu_sync();
        Ok(())
    }
}
