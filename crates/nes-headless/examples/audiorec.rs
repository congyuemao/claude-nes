//! Record audio with a scripted button press: audiorec <rom> <frames> <press_frame> <out.wav>
use nes_core::Nes;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let data = std::fs::read(&a[0]).expect("rom");
    let frames: u32 = a[1].parse().unwrap();
    let press: u32 = a[2].parse().unwrap();
    let mut nes = Nes::from_rom(&data).expect("load");
    nes.enable_audio(44_100);
    let mut s = Vec::new();
    for f in 0..frames {
        nes.set_buttons(0, if f >= press && f < press + 6 { 1 } else { 0 });
        nes.run_frame();
        nes.take_audio(&mut s);
    }
    let mut w = Vec::new();
    let len = (s.len() * 2) as u32;
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&(36 + len).to_le_bytes());
    w.extend_from_slice(b"WAVEfmt ");
    w.extend_from_slice(&16u32.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes());
    w.extend_from_slice(&44_100u32.to_le_bytes());
    w.extend_from_slice(&88_200u32.to_le_bytes());
    w.extend_from_slice(&2u16.to_le_bytes());
    w.extend_from_slice(&16u16.to_le_bytes());
    w.extend_from_slice(b"data");
    w.extend_from_slice(&len.to_le_bytes());
    for x in &s {
        w.extend_from_slice(&((x.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    std::fs::write(&a[3], w).unwrap();
    println!("{} samples", s.len());
}
