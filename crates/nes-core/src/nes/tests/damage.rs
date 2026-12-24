//! Save states travel between players. Whatever is in one, for any board,
//! loading it must fail cleanly or leave a console that runs and saves.

use super::boards::{for_each_case, headers, image, load, nth_case, thoroughness, Header, Random};
use super::*;

/// Where the interesting bytes of `state` are: everything but the console's
/// and the cartridge's memory and the picture, which may hold any value, and
/// the APU, which has tests of its own.
fn registers(nes: &Nes, state: &[u8]) -> Vec<std::ops::Range<usize>> {
    fn size<T: serde::Serialize + ?Sized>(value: &T) -> usize {
        bincode::serialized_size(value).unwrap() as usize
    }
    let machine_end = 12 + size(&nes.machine_ref());
    let apu_end = machine_end - size(&nes.controllers) - size(&nes.peripherals) - size(&nes.pending_strobe)
        - size(&nes.last_ctrl_read) - size(&nes.last_ctrl_value) - size(&nes.region) - 3;
    let ppu_end = apu_end - size(&nes.apu);
    let picture_end = ppu_end - 12;
    let picture = picture_end - 2 * crate::WIDTH * crate::HEIGHT;
    let ram = (12..200).find(|&i| state[i..i + 8] == 0x800u64.to_le_bytes()).unwrap() + 8;
    let base = nes.cart.base();
    let mapper = machine_end + 8;
    let mapper_end = mapper + nes.cart.save_state().len();
    let chr_ram = 8 + if base.chr_is_ram { base.chr.len() } else { 0 };
    let bank_maps = mapper + size(base);
    vec![
        12..ram,
        ram + 0x800..picture,
        picture_end..ppu_end,
        apu_end..machine_end + 8,
        bank_maps - 144..bank_maps,
        bank_maps..mapper_end - chr_ram,
        mapper_end..state.len() - 4,
    ]
}

fn seal(state: &mut [u8]) {
    let end = state.len() - 4;
    let mut crc = nes_cart::rom::Crc32::new();
    crc.update(&state[12..end]);
    state[end..].copy_from_slice(&crc.finish().to_le_bytes());
}

/// Returns how many damaged states were refused, and how many ran.
fn damage(seed: u32, header: Header, rounds: u32) -> (u32, u32) {
    let mut random = Random(seed);
    let rom = image(&mut random, header);
    let mut nes = load(&rom, header);
    nes.run_cycles((60_000 + random.below(60_000)).into());
    let label = format!("seed {seed:#x}, {header:?}");
    let good = nes.save_state();
    let ranges: Vec<_> = registers(&nes, &good).into_iter().filter(|r| !r.is_empty()).collect();
    let (mut refused, mut ran) = (0, 0);
    let mut audio = Vec::new();
    for round in 0..rounds {
        let mut state = good.clone();
        for _ in 0..=random.below(3) {
            let range = random.pick(&(0..ranges.len()).collect::<Vec<_>>());
            let at = ranges[range].start + random.below(ranges[range].len() as u32) as usize;
            let width = random.pick(&[1, 1, 1, 2, 4, 8]);
            let any = random.byte();
            let value = random.pick(&[0xff, 0x7f, 0x80, 0, any, any]);
            let end = (at + width).min(state.len() - 4);
            state[at..end].fill(value);
            if width > 1 && random.below(2) == 0 {
                state[end - 1] = 0x7f; // the largest signed value
            }
        }
        seal(&mut state);
        if nes.load_state(&state).is_err() {
            refused += 1;
            continue;
        }
        ran += 1;
        nes.run_cycles(random.pick(&[50, 400, 3000]));
        if round % 16 == 0 {
            nes.run_frame();
            nes.reset();
        }
        nes.take_audio(&mut audio);
        assert!(audio.len() < 4000 && audio.iter().all(|s| s.is_finite()), "{label} round {round}: sound");
        audio.clear();
        let own = nes.save_state();
        if let Err(e) = nes.load_state(&own) {
            panic!("{label} round {round}: refuses its own state after a damaged one: {e}");
        }
    }
    (refused, ran)
}

#[test]
fn damaged_states_of_every_board_are_refused_or_run() {
    let (rounds, from) = thoroughness();
    let mut headers = headers();
    if rounds == 0 {
        headers.retain(|header| header.sub == 0 && (header.chr == 0) == header.nes2);
    }
    let totals = std::sync::Mutex::new((0, 0));
    for_each_case(rounds.max(1) * headers.len() as u32, |i| {
        let (seed, header) = nth_case(&headers, from * headers.len() as u32 + i);
        let (refused, ran) = damage(seed, header, if rounds == 0 { 8 } else { 100 });
        let mut totals = totals.lock().unwrap();
        *totals = (totals.0 + refused, totals.1 + ran);
    });
    let (refused, ran) = totals.into_inner().unwrap();
    assert!(refused > ran / 10 && ran > refused / 10, "{refused} refused, {ran} ran");
}

/// Two clocks near the end of their range, which wrapping around would send
/// into an endless loop.
#[test]
fn a_state_from_the_end_of_time_is_refused() {
    let header = Header { mapper: 0, sub: 0, prg: 1, chr: 1, flags: 0, nes2: false, region: Region::Ntsc };
    let mut nes = load(&image(&mut Random(1), header), header);
    let mut other = load(&image(&mut Random(1), header), header);
    let good = nes.save_state();
    for ahead in [i64::MAX - 1000, i64::MAX / 2 + 1000] {
        other.load_state(&good).unwrap();
        other.master_clock += ahead / 4 * 4;
        other.ppu.master_clock += ahead / 4 * 4;
        let state = other.save_state();
        assert!(nes.load_state(&state).is_err_and(|e| e.contains("time since power-on")));
    }
    other.load_state(&good).unwrap();
    other.ppu.frame_count = u64::MAX;
    let state = other.save_state();
    assert!(nes.load_state(&state).is_err());
    assert!(nes.save_state() == good);
}
