use nes_core::InputDevice;
use std::path::Path;

enum Change {
    Buttons(u8),
    Paddle {
        port: usize,
        position: u8,
        fire: bool,
    },
}

/// Same input notation as the suite runner: ABSTUDLR or K<port>:<knob>[F].
fn change(value: &str) -> Change {
    if let Some(knob) = value.trim().strip_prefix('K') {
        let coords = knob.trim_end_matches('F');
        let (port, position) = coords.split_once(':').unwrap_or((coords, ""));
        return Change::Paddle {
            port: port.parse().unwrap_or(0),
            position: position.parse().unwrap_or(0),
            fire: knob.ends_with('F'),
        };
    }
    let mut bits = 0;
    for ch in value.bytes() {
        if let Some(bit) = b"ABSTUDLR"
            .iter()
            .position(|&b| b == ch.to_ascii_uppercase())
        {
            bits |= 1 << bit;
        }
    }
    Change::Buttons(bits)
}

pub fn ntsc_screenshot(
    rom: &Path,
    frames: u32,
    out: &str,
    input: Option<&str>,
) -> Result<(), String> {
    let data = std::fs::read(rom).map_err(|e| e.to_string())?;
    let mut nes = crate::runner::load_console(&data, rom)?;
    let mut events = Vec::new();
    for event in input.unwrap_or_default().split(';') {
        let (frame, value) = event.split_once('=').unwrap_or((event, ""));
        if let Ok(frame) = frame.trim().parse::<u32>() {
            let device_change = change(value);
            if let Change::Paddle { port, .. } = device_change {
                nes.set_device(port, InputDevice::Vaus);
            }
            events.push((frame, device_change));
        }
    }
    events.sort_by_key(|&(frame, _)| frame);
    let mut events = events.into_iter().peekable();
    for frame in 0..frames {
        while let Some((_, change)) = events.next_if(|&(at, _)| at == frame) {
            match change {
                Change::Buttons(bits) => nes.set_buttons(0, bits),
                Change::Paddle {
                    port,
                    position,
                    fire,
                } if port < 2 => nes.set_vaus(port, position, fire),
                Change::Paddle { .. } => {}
            }
        }
        nes.run_frame();
    }
    std::fs::write(out, crate::png::encode_ntsc(&nes)).map_err(|e| e.to_string())?;
    println!("saved {out} (jammed={})", nes.jammed);
    Ok(())
}
