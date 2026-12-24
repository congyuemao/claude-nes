//! Speed benchmark: `cargo run --release -p nes-headless --example bench -- <rom> [frames]`.
//! Prints frames per second with audio off and on (48 kHz), pressing Start
//! now and then so menus advance into gameplay.
use std::time::Instant;

fn run(rom: &[u8], frames: u32, audio: bool) -> f64 {
    let mut nes = nes_core::Nes::from_rom(rom).expect("rom");
    let mut sink = Vec::new();
    if audio {
        nes.enable_audio(48_000);
    }
    let start = Instant::now();
    for f in 0..frames {
        nes.set_buttons(0, if f % 120 < 3 { nes_core::BUTTON_START } else { 0 });
        nes.run_frame();
        if audio {
            sink.clear();
            nes.take_audio(&mut sink);
        }
    }
    frames as f64 / start.elapsed().as_secs_f64()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let rom = std::fs::read(&args[1]).expect("read rom");
    let frames = args.get(2).map_or(3600, |s| s.parse().expect("number of frames"));
    let quiet = run(&rom, frames, false);
    let loud = run(&rom, frames, true);
    println!("{frames} frames: {quiet:.0} fps without audio, {loud:.0} fps with audio ({:.1}x / {:.1}x real time)", quiet / 60.0988, loud / 60.0988);
}
