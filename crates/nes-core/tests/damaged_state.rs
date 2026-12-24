//! Save states can come from anywhere now that players exchange them. Whatever
//! is in one, loading it must fail cleanly or leave a console that runs.

use nes_core::Nes;

const ROM: &[u8] = include_bytes!("../../../games/star-basket/star-basket.nes");

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = nes_cart::rom::Crc32::new();
    crc.update(bytes);
    crc.finish()
}

#[test]
fn damaged_states_are_refused_or_run() {
    survives(Nes::from_rom(ROM).unwrap(), 3000);
}

#[test]
fn damaged_states_of_other_devices_are_refused_or_run() {
    let mut keyboard = Nes::from_rom(ROM).unwrap();
    keyboard.connect_keyboard(true);
    keyboard.set_key(12, true);
    survives(keyboard, 600);
    // The same program in an arcade cabinet, by its NES 2.0 header.
    let mut arcade = ROM.to_vec();
    arcade[7] = arcade[7] & 0xF0 | 0x09;
    arcade[8..16].copy_from_slice(&[0, 0, 0x70, 0, 0, 0x02, 0, 5]);
    let mut cabinet = Nes::from_rom(&arcade).unwrap();
    assert!(cabinet.vs_system().is_some());
    cabinet.set_vs_dips(0x5A);
    cabinet.insert_coin();
    survives(cabinet, 600);
}

fn survives(mut nes: Nes, rounds: u32) {
    nes.enable_audio(48_000);
    for _ in 0..90 {
        nes.run_frame();
    }
    nes.run_cycles(12_345);
    let good = nes.save_state();
    assert!(nes.load_state(&good).is_ok());

    // Everything but the picture and the memories, which may hold any value.
    let frame = nes.frame_buffer()[..64].iter().flat_map(|p| p.to_le_bytes()).collect::<Vec<_>>();
    let picture = good.windows(128).position(|w| w == frame).unwrap();
    let base = nes.cart.base();
    let mut memories = vec![40 + 8..40 + 8 + 0x800, picture + 4..picture + 2 * 61440];
    for memory in [&base.prg_ram, &base.ciram, &base.chr].into_iter().filter(|m| !m.is_empty()) {
        // Each comes after its length.
        let start = [&(memory.len() as u64).to_le_bytes()[..], &memory[..32]].concat();
        if let Some(at) = good[picture..].windows(40).position(|w| w == start) {
            memories.push(picture + at + 8..picture + at + 8 + memory.len());
        }
    }
    assert!(memories.len() >= 4, "{memories:?}");
    let registers: Vec<usize> = (12..good.len() - 4).filter(|at| !memories.iter().any(|m| m.contains(at))).collect();

    let mut random = 0x1357_9bdfu32;
    let mut next = || {
        random ^= random << 13;
        random ^= random >> 17;
        random ^= random << 5;
        random
    };
    let (mut refused, mut ran) = (0, 0);
    let mut audio = Vec::new();
    for round in 0..rounds {
        let mut state = good.clone();
        for _ in 0..=round % 3 {
            let at = registers[next() as usize % registers.len()];
            state[at] = if round % 2 == 0 { next() as u8 } else { [0xff, 0x7f, 0x80, 0][next() as usize % 4] };
        }
        let end = state.len() - 4;
        let sum = crc32(&state[12..end]);
        state[end..].copy_from_slice(&sum.to_le_bytes());
        if nes.load_state(&state).is_err() {
            refused += 1;
            continue;
        }
        ran += 1;
        nes.run_cycles(400);
        if ran % 25 == 0 {
            nes.run_frame();
        }
        nes.take_audio(&mut audio);
        assert!(audio.len() < 5000, "round {round}: {} samples", audio.len());
        audio.clear();
    }
    assert!(refused > rounds / 4 && ran > rounds / 4, "{refused} refused, {ran} ran");
}
