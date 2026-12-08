//! Debug helper: print the PPU scanline/dot each time the CPU enters the IRQ vector.
//! usage: cargo run --release -p nes-headless --example irqlog -- <rom> <frames>
use nes_core::Nes;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let data = std::fs::read(&args[0]).expect("read rom");
    let frames: u64 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(10);
    let mut nes = Nes::from_rom(&data).expect("load");
    let irq_vec = nes.peek(0xFFFE) as u16 | (nes.peek(0xFFFF) as u16) << 8;
    let start = nes.ppu.frame_count;
    let mut count_in_frame = 0;
    let mut last_frame = start;
    while nes.ppu.frame_count < start + frames {
        let before = nes.pc;
        nes.step();
        if nes.pc == irq_vec && before != irq_vec {
            if nes.ppu.frame_count != last_frame {
                last_frame = nes.ppu.frame_count;
                count_in_frame = 0;
                println!("-- frame {}", last_frame);
            }
            count_in_frame += 1;
            // irq_handler starts with BIT $4015 (3 bytes) then INC zp: read that zp counter.
            let zp = nes.peek(irq_vec + 4) as u16;
            print!("{}:{}/{}[{}] ", count_in_frame, nes.ppu.scanline, nes.ppu.dot, nes.peek(zp));
            if count_in_frame % 10 == 0 {
                println!();
            }
        }
    }
    println!();
}
