use nes_core::{Nes, Region};

fn rom(tag: u8) -> Vec<u8> {
    let mut bytes = vec![0; 16 + 0x4000];
    bytes[..4].copy_from_slice(b"NES\x1a");
    bytes[4] = 1;
    bytes[16..19].copy_from_slice(&[0x4c, 0x00, 0x80]); // JMP $8000
    bytes[19] = tag;
    bytes[16 + 0x3ffc..16 + 0x3ffe].copy_from_slice(&0x8000u16.to_le_bytes());
    bytes
}

#[test]
fn invalid_states_leave_the_running_console_intact() {
    let mut nes = Nes::from_rom(&rom(42)).unwrap();
    nes.enable_audio(48_000);
    nes.run_cycles(12_345);
    let state = nes.save_state();
    let mut wrong_version = state.clone();
    wrong_version[4..8].fill(0xff);
    let mut damaged = state.clone();
    damaged[100] ^= 1;
    let mut trailing = state.clone();
    trailing.push(0);
    let other = Nes::from_rom(&rom(41)).unwrap().save_state();
    for (invalid, reason) in [
        (&[][..], "header"),
        (&state[..12], "Truncated"),
        (&wrong_version, "version"),
        (&other, "different ROM"),
        (&damaged, "checksum"),
        (&trailing, "checksum"),
    ] {
        assert!(nes.load_state(invalid).unwrap_err().contains(reason));
        assert_eq!(nes.save_state(), state);
    }

    // Same PRG/CHR CRC and mapper, different cartridge RAM size. Detection happens
    // inside the mapper after all the CPU, PPU and APU data has been decoded.
    let mut larger = rom(42);
    larger[8] = 2; // iNES PRG RAM in 8 KiB units
    let bad_mapper = Nes::from_rom(&larger).unwrap().save_state();
    assert!(nes.load_state(&bad_mapper).unwrap_err().contains("memory"));
    assert_eq!(nes.save_state(), state);
    let mut pending = Vec::new();
    nes.take_audio(&mut pending);
    assert!(!pending.is_empty());
}

#[test]
fn loading_mid_frame_keeps_the_host_audio_configuration() {
    let bytes = rom(42);
    let mut nes = Nes::from_rom(&bytes).unwrap();
    nes.set_region(Region::Pal);
    nes.enable_audio(48_000);
    nes.run_cycles(13457);
    let state = nes.save_state();

    let mut fresh = Nes::from_rom(&bytes).unwrap();
    fresh.load_state(&state).unwrap();
    assert_eq!(fresh.region, Region::Pal);
    fresh.run_frame();
    let mut samples = Vec::new();
    fresh.take_audio(&mut samples);
    assert!(samples.is_empty());

    for rate in [44_100, 96_000] {
        nes.enable_audio(rate);
        nes.run_frame();
        nes.load_state(&state).unwrap();
        nes.take_audio(&mut samples);
        assert!(samples.is_empty());
        let start = nes.cycle_count;
        nes.run_frame();
        nes.take_audio(&mut samples);
        let expected = (nes.cycle_count - start) as f64 * f64::from(rate) / nes.region.cpu_hz();
        assert_eq!(samples.len(), expected.floor() as usize);
        assert_eq!(nes.frame_buffer(), fresh.frame_buffer());
        assert_eq!(nes.cpu_state(), fresh.cpu_state());
        samples.clear();
    }
}
