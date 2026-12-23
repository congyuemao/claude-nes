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
    let mut nes = Nes::from_rom(ROM).unwrap();
    nes.enable_audio(48_000);
    for _ in 0..90 {
        nes.run_frame();
    }
    nes.run_cycles(12_345);
    let good = nes.save_state();
    assert!(nes.load_state(&good).is_ok());

    // Everything but RAM and the picture, which may hold any value.
    let frame = nes.frame_buffer()[..64].iter().flat_map(|p| p.to_le_bytes()).collect::<Vec<_>>();
    let picture = good.windows(128).position(|w| w == frame).unwrap();
    let registers: Vec<usize> =
        (12..40).chain(40 + 8 + 0x800..picture + 4).chain(picture + 2 * 61440..good.len() - 4).collect();

    let mut random = 0x1357_9bdfu32;
    let mut next = || {
        random ^= random << 13;
        random ^= random >> 17;
        random ^= random << 5;
        random
    };
    let (mut refused, mut ran) = (0, 0);
    let mut audio = Vec::new();
    for round in 0..3000 {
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
    assert!(refused > 200 && ran > 200, "{refused} refused, {ran} ran");
}
