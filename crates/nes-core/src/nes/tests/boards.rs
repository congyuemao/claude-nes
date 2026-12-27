//! Every board under a random program: running late must not show, and a save
//! state taken at any moment must go on in another console as if nothing had
//! happened. `NES_FUZZ=3 cargo test --release -p nes-core tests::` goes through
//! all kinds of all boards three times, which takes some minutes.

use super::*;
use crate::controller::InputDevice;

pub(super) struct Random(pub u32);

impl Random {
    pub fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 >> 3
    }
    pub fn below(&mut self, n: u32) -> u32 {
        self.next() % n
    }
    pub fn byte(&mut self) -> u8 {
        self.next() as u8
    }
    pub fn pick<T: Copy>(&mut self, from: &[T]) -> T {
        from[self.below(from.len() as u32) as usize]
    }
}

/// A cartridge as the header describes it.
#[derive(Clone, Copy, Debug)]
pub(super) struct Header {
    pub mapper: u16,
    pub sub: u8,
    /// 16 KiB PRG and 8 KiB CHR banks (0: CHR RAM).
    pub prg: u8,
    pub chr: u8,
    /// Mirroring, battery, trainer and four-screen bits.
    pub flags: u8,
    pub nes2: bool,
    pub region: Region,
}

/// An address where a game would find one of the board's registers.
fn board_register(random: &mut Random, mapper: u16) -> u16 {
    let bits = random.next() as u16;
    match (mapper, bits % 8) {
        (5, 0..=5) => random.pick(&[
            0x5000, 0x5002, 0x5003, 0x5010, 0x5011, 0x5015, 0x5100, 0x5101, 0x5102, 0x5103, 0x5104, 0x5105, 0x5106,
            0x5107, 0x5113, 0x5114, 0x5115, 0x5116, 0x5117, 0x5120, 0x5123, 0x5127, 0x5128, 0x512b, 0x5130, 0x5200,
            0x5201, 0x5202, 0x5203, 0x5203, 0x5204, 0x5204, 0x5205, 0x5206, 0x5c00, 0x5fc0,
        ]),
        (19, 0..=3) => random.pick(&[0x4800, 0x5000, 0x5800, 0xf800]) | bits >> 4 & 0x7ff,
        (18, 0..=5) => 0x8000 | bits & 0x7000 | bits >> 4 & 3,
        (80 | 82 | 207, 0..=5) => 0x7ef0 | bits >> 4 & 15,
        (20, 0..=4) => random.pick(&[0x4020, 0x4030, 0x4040, 0x4080, 0x4080]) | bits >> 4 & 15,
        (_, 0) => 0x4100 | bits >> 4 & 0x10f,
        (_, 1) => 0x5000 | bits >> 4 & 0xfff,
        (_, 2) => 0x6000 | bits >> 3 & 0x1fff,
        _ => 0x8000 | bits & 0x7000 | random.pick(&[0, 0, 0x800, 0xfe0]) | random.below(32) as u16,
    }
}

/// One 8 KiB PRG page of code that pokes at everything. Any page works at any
/// of the four addresses, so bank switches only lead into other code.
pub(super) fn page(random: &mut Random, mapper: u16) -> Vec<u8> {
    let mut code = Vec::with_capacity(0x2000);
    fn block(code: &mut Vec<u8>, random: &mut Random, mapper: u16) {
        let store = |code: &mut Vec<u8>, address: u16, value: u8| {
            code.extend([0xa9, value, 0x8d]);
            code.extend(address.to_le_bytes());
        };
        let value = random.byte();
        match random.below(40) {
            0..=9 => {
                let address = board_register(random, mapper);
                store(code, address, value);
            }
            10 | 11 => {
                // A select and its data, for the boards that work that way.
                let data = random.pick(&[0x8001, 0xa000, 0xc000, 0xe000]);
                store(code, 0x8000, value);
                store(code, data, random.byte());
            }
            12 | 13 if matches!(mapper, 16 | 157 | 159) => {
                // A byte for the EEPROM: SDA in bit 6, SCL in bit 5.
                let port = random.pick(&[0x600d, 0x800d]);
                if value & 3 != 0 {
                    for lines in [0x60, 0x20, 0x00] {
                        store(code, port, lines); // start
                    }
                }
                let byte = random.pick(&[0xa0, 0xa0, 0xa1, value]);
                for bit in (0..8).rev() {
                    let data = (byte >> bit & 1) << 6;
                    for lines in [data, data | 0x20, data] {
                        store(code, port, lines);
                    }
                }
                for lines in [0x40, 0x60, 0x40] {
                    store(code, port, lines); // acknowledge
                }
            }
            12 | 13 => {
                // MMC1: five bits, two cycles apart at least.
                let address = random.pick(&[0x8000u16, 0xa000, 0xc000, 0xe000]);
                code.extend([0xa9, value]);
                for _ in 0..5 {
                    code.push(0x8d);
                    code.extend(address.to_le_bytes());
                    code.push(0x4a);
                }
            }
            14 | 15 => store(code, 0x2000, value | 0x80 & random.byte()),
            16 | 17 => store(code, 0x2001, value | 0x18),
            18 => store(code, 0x2001, value & random.byte()),
            19 => store(code, 0x2003 + random.below(3) as u16, value),
            20 => {
                store(code, 0x2006, value & 0x3f);
                store(code, 0x2006, random.byte());
                if value & 1 != 0 {
                    store(code, 0x2007, random.byte());
                }
            }
            21 => store(code, 0x4014, value & 7),
            22 | 23 => store(code, 0x4000 + random.below(0x18) as u16, value),
            24 => {
                store(code, 0x4010, 0x0f);
                store(code, 0x4013, value & 3);
                store(code, 0x4015, 0x1f);
            }
            25..=27 => {
                let address = random.pick(&[0x2002u16, 0x2002, 0x2004, 0x2007, 0x4015, 0x4016, 0x4017]);
                code.push(random.pick(&[0xad, 0xad, 0x2c, 0xbd, 0xee]));
                code.extend(address.to_le_bytes());
            }
            28 | 29 => {
                code.push(random.pick(&[0xad, 0xae, 0xee]));
                code.extend(board_register(random, mapper).to_le_bytes());
            }
            30 => code.push(0x58),
            31 => code.push(random.pick(&[0x78, 0x58, 0x28, 0x08])),
            32 => code.extend([0x85, value]),
            33 => code.extend([0xa6, value]),
            34 => code.extend([0xe8, 0x95, value]),
            35..=37 => code.extend([0xa2, value | 1, 0xca, 0xd0, 0xfd]),
            38 => code.extend([0xa0, value & 7 | 1, 0xa2, 0, 0xca, 0xd0, 0xfd, 0x88, 0xd0, 0xf8]),
            _ => {
                code.push(0x4c);
                code.extend((0x8000 | random.next() as u16 & 0x7f00).to_le_bytes());
            }
        }
    }
    while code.len() < 0x1e00 {
        block(&mut code, random, mapper);
    }
    code.truncate(0x1eb0);
    code.extend([0x4c, 0x00, random.pick(&[0x80, 0xa0, 0xc0, 0xe0])]);
    // $xEC0, the interrupts: a few blocks each, then RTI.
    for end in [0x1f00, 0x1f80] {
        code.resize(end, 0xea);
        for _ in 0..random.below(5) {
            block(&mut code, random, mapper);
        }
        code.push(0x40);
    }
    code.resize(0x1ffa, 0x40);
    code.extend([0x00, 0xff, 0x00, 0xe0, 0x80, 0xff]);
    code
}

/// The game file for a header. For "mapper 20", the Famicom Disk System, that
/// is a BIOS and a disk.
pub(super) fn image(random: &mut Random, header: Header) -> Vec<u8> {
    let Header { mapper, sub, prg, chr, flags, nes2, region } = header;
    if mapper == 20 {
        let mut rom = page(random, mapper);
        for _ in 0..=chr {
            let side = rom.len();
            rom.extend(b"\x01*NINTENDO-HVC*");
            rom.extend((15..65500).map(|_| random.byte() & random.byte()));
            rom[side + 56] = 2; // block 2: how many files there are
        }
        return rom;
    }
    let mut rom = vec![0; 16];
    rom[..8].copy_from_slice(&[b'N', b'E', b'S', 0x1a, prg, chr, (mapper << 4) as u8 | flags, mapper as u8 & 0xf0]);
    if nes2 {
        rom[7] |= 8;
        rom[8] = sub << 4 | (mapper >> 8) as u8;
        // 8 KiB of RAM, or 16 to 32 on the boards that can switch it.
        let more = if matches!(mapper, 1 | 5 | 69) { random.pick(&[0, 0x77, 0x90]) } else { 0 };
        rom[10] = more | if flags & 2 != 0 { 0x70 } else { 0x07 };
        rom[11] = if chr == 0 { 7 } else { 0 };
        rom[12] = [0, 1, 3][region as usize];
        // Often for the boards that were made for arcade cabinets, now and then
        // for the others: a header can say so of any.
        let often = matches!(mapper, 0 | 1 | 2 | 4 | 67 | 75 | 99 | 206);
        if region == Region::Ntsc && random.below(if often { 2 } else { 4 }) == 0 {
            // With any of its PPUs and protection chips.
            rom[7] |= 1;
            rom[13] = random.below(5) as u8 * 16 + random.pick(&[0, 2, 3, 4, 5, 8, 9, 10, 11]);
            rom[15] = 4 + random.below(2) as u8;
        }
    } else {
        rom[9] = u8::from(region == Region::Pal);
    }
    if flags & 4 != 0 {
        rom.extend((0..512).map(|_| random.byte()));
    }
    // A few different pages are enough.
    let pages: [Vec<u8>; 6] = std::array::from_fn(|_| page(random, mapper));
    for _ in 0..usize::from(prg) * 2 {
        rom.extend_from_slice(&pages[random.below(6) as usize]);
    }
    rom.extend((0..usize::from(chr) * 0x2000).map(|_| random.byte() & random.byte()));
    rom
}

pub(super) fn load(rom: &[u8], header: Header) -> Nes {
    let nes = if header.mapper == 20 { Nes::from_disk(&rom[0x2000..], &rom[..0x2000]) } else { Nes::from_rom(rom) };
    let mut nes = nes.unwrap_or_else(|e| panic!("{header:?}: {e}"));
    nes.enable_audio(48_000);
    nes
}

/// Run one random game for `frames` frames, on a console that does everything
/// in step, on a normal one, and on one that moves through save states.
pub(super) fn compare(seed: u32, header: Header, frames: u32) -> u32 {
    let mut random = Random(seed);
    let rom = image(&mut random, header);
    let label = format!("seed {seed:#x}, {header:?}");
    let mut consoles: [Nes; 3] = std::array::from_fn(|_| load(&rom, header));
    consoles[0].in_step = true;
    consoles[0].choose_ppu_sync();
    let mut samples: [Vec<f32>; 3] = Default::default();
    let mut interrupts = 0;
    let end = consoles[0].ppu.frame_count + u64::from(frames);
    while consoles[0].ppu.frame_count < end {
        let cycles = match random.below(8) {
            0 => None,
            1..=3 => Some(random.below(20_000)),
            _ => Some(random.below(300)),
        };
        let (action, address, value) = (random.below(24), board_register(&mut random, header.mapper), random.byte());
        let port = usize::from(value & 1);
        for nes in &mut consoles {
            match cycles {
                None => nes.run_frame(),
                Some(cycles) => nes.run_cycles(cycles.into()),
            }
            if nes.jammed {
                nes.reset();
            }
            match action {
                0..=2 => nes.write(address, value),
                3..=5 => nes.write(0x2000 | u16::from(value >> 5), value << 1),
                6 => _ = nes.read(address),
                7 => nes.set_buttons(port, value),
                8 => nes.set_device(port, InputDevice::Zapper),
                9 => nes.set_zapper(port, Some((value, value)), value & 2 != 0),
                10 if value < 16 => nes.reset(),
                _ => {}
            }
        }
        let seen = consoles.each_ref().map(|nes| (nes.cpu_state(), nes.open_bus));
        assert_eq!(seen[0], seen[1], "{label}: running late shows");
        assert_eq!(seen[0], seen[2], "{label}: moving shows");
        interrupts += u32::from(consoles[0].cart.irq());
        if action >= 18 || cycles.is_none() {
            let states = consoles.each_mut().map(|nes| {
                nes.settle();
                let picture = nes.ppu.hide_picture();
                let state = nes.save_state();
                nes.ppu.show_picture(picture);
                state
            });
            for (nes, samples) in consoles.iter_mut().zip(&mut samples) {
                samples.clear();
                nes.take_audio(samples);
            }
            assert!(samples[0] == samples[1], "{label}: late sound");
            assert!(states[0] == states[1], "{label}: running late shows in the state");
            assert!(states[0] == states[2], "{label}: moving shows in the state");
            let pictures = consoles.each_ref().map(|nes| nes.frame_buffer());
            assert!(pictures[0] == pictures[1] && pictures[0] == pictures[2], "{label}: picture");
            if action >= 21 {
                let state = consoles[2].save_state();
                let mut fresh = load(&rom, header);
                if let Err(e) = fresh.load_state(&state) {
                    panic!("{label}: own state refused: {e}");
                }
                assert!(fresh.save_state() == state, "{label}: state changed by loading");
                consoles[2] = fresh;
            }
        }
    }
    interrupts
}

/// Every board, with ROM or RAM for its patterns, with and without a battery,
/// under old and new headers.
pub(super) fn headers() -> Vec<Header> {
    let mut all = Vec::new();
    for mapper in nes_cart::SUPPORTED.iter().copied().chain([20]) {
        // The submappers that make a difference.
        let submappers: &[u8] = match mapper {
            1 => &[0, 5],
            2 | 3 | 7 | 11 => &[0, 2],
            4 => &[0, 1, 2, 4],
            16 | 19 => &[0, 1, 2, 3, 4, 5],
            21 | 23 | 25 | 30 => &[0, 1, 2, 3],
            32 | 61 | 68 | 71 | 86 | 200 | 206 | 232 => &[0, 1],
            34 | 85 | 210 | 227 => &[0, 1, 2],
            78 => &[0, 3],
            185 => &[0, 4, 5],
            268 => &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
            _ => &[0],
        };
        for &sub in submappers {
            for (chr, flags, nes2) in [(4, 0, true), (0, 2, true), (4, 1, false), (0, 3, false)] {
                if nes2 || sub == 0 && mapper < 256 {
                    // The PPU can switch the upper half of 512 KiB on these two.
                    let prg = if matches!(mapper, 1 | 153) { 32 } else { 8 };
                    all.push(Header { mapper, sub, prg, chr, flags, nes2, region: Region::Ntsc });
                }
            }
        }
    }
    all
}

/// How often to go through all boards: once, and only a little, unless
/// `NES_FUZZ` asks for more. The starting point moves with `NES_FUZZ_FROM`.
pub(super) fn thoroughness() -> (u32, u32) {
    let number = |name: &str| std::env::var(name).ok().map(|value| value.parse().unwrap());
    (number("NES_FUZZ").unwrap_or(0), number("NES_FUZZ_FROM").unwrap_or(0))
}

/// Share `count` cases among a few threads.
pub(super) fn for_each_case(count: u32, case: impl Fn(u32) + Sync) {
    let next = std::sync::atomic::AtomicU32::new(0);
    std::thread::scope(|scope| {
        for _ in 0..3 {
            scope.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if i >= count {
                    break;
                }
                case(i);
            });
        }
    });
}

/// Case `i` of a run through all boards: a seed, and a header with another
/// size, trainer, mirroring and TV system each time around.
pub(super) fn nth_case(headers: &[Header], i: u32) -> (u32, Header) {
    let round = i / headers.len() as u32;
    let mut header = headers[i as usize % headers.len()];
    if header.nes2 {
        header.region = [Region::Ntsc, Region::Ntsc, Region::Pal, Region::Dendy][round as usize % 4];
    }
    header.flags |= (round >> 1 & 1) as u8 | if round % 5 == 4 { 4 } else { 0 };
    if round != 0 {
        header.prg = [32, 2, 16, 8, 1][round as usize % 5];
    }
    ((i + 1).wrapping_mul(0x9e37_79b9) | 1, header)
}

#[test]
fn no_board_shows_that_the_console_runs_late() {
    let (rounds, from) = thoroughness();
    let mut headers = headers();
    if rounds == 0 {
        // One header per board, a different kind for each.
        let mut n = 0;
        headers.retain(|header| {
            n += 1;
            n % 4 == header.mapper % 4 && header.sub == 0 || header.sub != 0 && header.chr != 0 || header.mapper == 1
        });
    }
    let count = rounds.max(1) * headers.len() as u32;
    let interrupts = std::sync::atomic::AtomicU32::new(0);
    for_each_case(count, |i| {
        let (seed, header) = nth_case(&headers, from * headers.len() as u32 + i);
        // Boards that watch the PPU or interrupt have more to get wrong.
        let hooks = load(&image(&mut Random(seed), header), header).cart.hooks();
        let frames = if rounds != 0 { 6 } else if hooks == nes_cart::Hooks::NONE { 1 } else { 4 };
        interrupts.fetch_add(compare(seed, header, frames), std::sync::atomic::Ordering::Relaxed);
    });
    assert!(interrupts.into_inner() > count / 10, "hardly any board interrupted");
}
