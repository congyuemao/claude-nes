//! Replay the same two-player input stream from a save state and compare
//! every frame and audio block, in the same console and in a new one.
use nes_core::Nes;
use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;

fn advance(nes: &mut Nes, frame: u32, audio: &mut Vec<f32>) {
    // Hold directions for several frames and periodically press Start and A.
    let pad = [0x80, 0x81, 0x08, 0x40, 0x42, 0, 0x10, 0x20];
    nes.set_buttons(0, pad[(frame / 7 % 8) as usize]);
    nes.set_buttons(1, pad[(frame / 11 % 8) as usize]);
    nes.run_frame();
    audio.clear();
    nes.take_audio(audio);
}

fn hashes(nes: &Nes, samples: &[f32]) -> (u64, u64) {
    let mut video = DefaultHasher::new();
    nes.frame_buffer().hash(&mut video);
    let mut audio = DefaultHasher::new();
    samples.len().hash(&mut audio);
    for sample in samples {
        sample.to_bits().hash(&mut audio);
    }
    (video.finish(), audio.finish())
}

/// A stopped console, a still picture and silence would match whatever a save
/// state left out, so such a run compares nothing.
fn proves_something(jammed: bool, samples: usize, frames: &[(u64, u64)]) -> Result<(), String> {
    let different = |pick: fn(&(u64, u64)) -> u64| frames.iter().map(pick).collect::<HashSet<_>>().len();
    if jammed {
        Err("the console locked up, so there is nothing to compare".into())
    } else if samples == 0 {
        Err("the console gave no sound samples to compare".into())
    } else if different(|f| f.0) < 2 {
        Err(format!("the picture never changed in the {} replayed frames, so they prove nothing; try more frames", frames.len()))
    } else {
        Ok(())
    }
}

pub fn run(path: &str, frames: u32) -> Result<(), String> {
    let named = |e: String| format!("{path}: {e}");
    let mut nes = crate::open(Path::new(path))?;
    nes.enable_audio(48_000);
    let mut audio = Vec::new();
    for i in 0..frames {
        advance(&mut nes, i, &mut audio);
    }
    let state = nes.save_state();
    let mut expected = Vec::new();
    let mut samples = 0;
    for i in 0..frames {
        advance(&mut nes, frames.wrapping_add(i), &mut audio);
        samples += audio.len();
        expected.push(hashes(&nes, &audio));
    }
    let end = nes.save_state();
    proves_something(nes.jammed, samples, &expected).map_err(named)?;
    replay(&mut nes, &state, &expected, &end).map_err(named)?;
    // A new console has none of this one's leftovers to fall back on.
    let mut fresh = crate::open(Path::new(path))?;
    fresh.enable_audio(48_000);
    replay(&mut fresh, &state, &expected, &end).map_err(|e| named(format!("in a new console: {e}")))?;
    println!(
        "{path}: mapper {}, {} bytes, {frames} replayed frames and audio blocks matched",
        nes.mapper_id,
        state.len()
    );
    Ok(())
}

fn replay(nes: &mut Nes, state: &[u8], expected: &[(u64, u64)], end: &[u8]) -> Result<(), String> {
    nes.load_state(state)?;
    let mut audio = Vec::new();
    for (i, want) in expected.iter().enumerate() {
        advance(nes, (expected.len() as u32).wrapping_add(i as u32), &mut audio);
        let got = hashes(nes, &audio);
        if got != *want {
            return Err(format!("video/audio mismatch at replay frame {}: {got:x?} vs {want:x?}", i + 1));
        }
    }
    if nes.save_state() != end {
        return Err("final machine states differ".into());
    }
    Ok(())
}
