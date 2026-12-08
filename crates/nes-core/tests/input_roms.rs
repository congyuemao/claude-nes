//! Run with `cargo test --release -p nes-core --test input_roms -- --ignored`
//! when the third-party cartridges are installed in test-roms/.
use nes_core::{InputDevice, Nes, BUTTON_A, BUTTON_DOWN, BUTTON_RIGHT, BUTTON_START, WIDTH};
use std::path::Path;

fn cartridge(path: &str) -> Nes {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../test-roms")
        .join(path);
    Nes::from_rom(&std::fs::read(path).unwrap()).unwrap()
}

fn frames(nes: &mut Nes, count: u32) {
    for _ in 0..count {
        nes.run_frame();
    }
}

#[test]
#[ignore = "requires vaus-test.nes"]
fn vaus_demo_reads_the_port_two_knob_and_button() {
    let mut nes = cartridge("ntr/vaus-test/vaus-test.nes");
    nes.set_device(1, InputDevice::Vaus);
    frames(&mut nes, 60);
    // main.s chooses CONTROL_ARKANOID_NES when the paddle button is pressed.
    for (position, pressed) in [(64, true), (197, false), (33, false)] {
        nes.set_vaus(1, position, pressed);
        frames(&mut nes, 4);
        assert_eq!(nes.peek(0x19), 3, "control_type");
        assert_eq!(nes.peek(0x1c), position, "indicator_x");
    }
}

#[test]
#[ignore = "requires PaddleTest.nes"]
fn paddle_test_three_updates_its_indicator_on_port_one() {
    let mut nes = cartridge("ntr/PaddleTest3/PaddleTest.nes");
    // ReadPaddle and NMI both read $4016 in this ROM.
    nes.set_device(0, InputDevice::Vaus);
    frames(&mut nes, 60);
    for (position, pressed) in [(0x64, false), (0xc5, true), (0x50, false)] {
        nes.set_vaus(0, position, pressed);
        frames(&mut nes, 4);
        assert_eq!(nes.peek(0x200), 0x47, "connected indicator Y");
        assert_eq!(
            nes.peek(0x201),
            if pressed { 2 } else { 1 },
            "green/red tile"
        );
        assert_eq!(nes.peek(0x203), position - 0x30, "knob indicator X");
    }
}

#[test]
#[ignore = "requires Action 53 compo19.nes"]
fn falling_tiles_scores_an_aimed_shot() {
    let mut nes = cartridge("homebrew/a53-19/compo19.nes");
    nes.set_device(1, InputDevice::Zapper);
    // Enter Runners-Up, select Falling Tiles, then start an Easy game.
    for frame in 0..973 {
        let buttons = match frame {
            100..103 | 320..323 | 430..433 | 560..563 | 700..703 | 800..803 => BUTTON_START,
            165..168 => BUTTON_RIGHT,
            210..213 | 670..673 | 685..688 => BUTTON_DOWN,
            230..233 => BUTTON_A,
            _ => 0,
        };
        nes.set_buttons(0, buttons);
        nes.run_frame();
    }
    let before_shot = nes.save_state();
    // The first tile is in the leftmost scoring box. Read the last score digit
    // from the rendered HUD to distinguish 0001 from a miss (0000).
    let zero = [0x38, 0x44, 0x44, 0x44, 0x44, 0x44, 0x38];
    let one = [0x30, 0x10, 0x10, 0x10, 0x10, 0x10, 0x38];
    for (aim, expected) in [
        (None, zero),
        (Some((176, 188)), zero),
        (Some((80, 188)), one),
    ] {
        nes.load_state(&before_shot).unwrap();
        nes.set_zapper(1, aim, true);
        frames(&mut nes, 6);
        nes.set_zapper(1, aim, false);
        frames(&mut nes, 26);
        let frame = nes.frame_buffer();
        let glyph: Vec<_> = (65..72)
            .map(|y| {
                (40..48).fold(0u8, |bits, x| {
                    (bits << 1) | u8::from(frame[y * WIDTH + x] != frame[0])
                })
            })
            .collect();
        assert_eq!(glyph, expected, "aim {aim:?}");
    }
}
