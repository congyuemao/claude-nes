//! Replay the same two-player input stream and compare every frame and audio block.
use nes_core::Nes;
use std::hash::{DefaultHasher, Hash, Hasher};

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

pub fn run(path: &str, frames: u32) -> Result<(), String> {
    let rom = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    let mut nes = Nes::from_rom(&rom)?;
    nes.enable_audio(48_000);
    let mut audio = Vec::new();
    for i in 0..frames {
        advance(&mut nes, i, &mut audio);
    }
    let state = nes.save_state();
    let mut expected = Vec::new();
    for i in 0..frames {
        advance(&mut nes, frames.wrapping_add(i), &mut audio);
        expected.push(hashes(&nes, &audio));
    }
    let end = nes.save_state();
    nes.load_state(&state)?;
    for (i, want) in expected.into_iter().enumerate() {
        advance(&mut nes, frames.wrapping_add(i as u32), &mut audio);
        let got = hashes(&nes, &audio);
        if got != want {
            return Err(format!(
                "{path}: video/audio mismatch at replay frame {}: {got:x?} vs {want:x?}",
                i + 1
            ));
        }
    }
    if nes.save_state() != end {
        return Err(format!("{path}: final machine states differ"));
    }
    println!(
        "{path}: mapper {}, {} bytes, {frames} replayed frames and audio blocks matched",
        nes.mapper_id,
        state.len()
    );
    Ok(())
}
