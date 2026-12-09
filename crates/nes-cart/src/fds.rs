//! Famicom Disk System: the RAM adapter (32 KiB PRG RAM at `$6000-$DFFF`,
//! 8 KiB CHR RAM, the 8 KiB BIOS ROM at `$E000`, a CPU-cycle timer IRQ),
//! its disk drive and its sound channel. See the NESdev wiki, "Family
//! Computer Disk System", "FDS disk format" and "FDS BIOS".
//!
//! `.fds` images store each side's blocks without the gaps, start marks and
//! CRCs of the magnetic surface. The drive here rebuilds those so the BIOS
//! reads the bytes with the timing it expects, one every 149 CPU cycles.

use crate::fds_audio::FdsAudio;
use crate::rom::Crc32;
use crate::{CartBase, ConsoleType, Mapper, Mirroring, RomInfo, Timing};

/// Bytes per side in an `.fds` image.
pub const SIDE_BYTES: usize = 65500;
/// The BIOS routine that compares the inserted side's header with the 10
/// bytes the game asks for (pointer in `$00/$01`, `$FF` matches anything).
pub const BIOS_CHECK_DISK_HEADER: u16 = 0xe445;

const LEAD_IN: usize = 28300 / 8;
const BLOCK_GAP: usize = 976 / 8;
/// 96.4 kbit/s: a byte every 149 CPU cycles.
const BYTE_CYCLES: u32 = 149;
/// From the head's return to the outer edge until data passes under it.
const REWIND_CYCLES: u32 = 50_000;
/// A disk left out this long (about a second) is seen as swapped.
const SWAP_CYCLES: u32 = 1_800_000;
/// Automatic swaps: once the game has moved no disk data for this long (77
/// frames, as in Mesen), a game reading `$4032` is taken to be waiting for
/// another side. Some games keep the motor running while they wait.
const IDLE_CYCLES: u32 = 2_300_000;

/// An `.fds` image, with or without its 16-byte `FDS\x1a` header, or a raw
/// side starting with the disk info block.
pub fn is_disk_image(data: &[u8]) -> bool {
    data.starts_with(b"FDS\x1a") || data.len() > 15 && data[0] == 1 && &data[1..15] == b"*NINTENDO-HVC*"
}

/// The sides of an `.fds` image.
pub fn disk_sides(data: &[u8]) -> Result<Vec<&[u8]>, String> {
    let body = if data.starts_with(b"FDS\x1a") { data.get(16..).unwrap_or(&[]) } else { data };
    let sides: Vec<&[u8]> = body
        .chunks(SIDE_BYTES)
        .take_while(|side| side.len() > 15 && side[0] == 1 && &side[1..15] == b"*NINTENDO-HVC*")
        .collect();
    if sides.is_empty() {
        return Err("Not a Famicom Disk System image (no disk info block)".into());
    }
    Ok(sides)
}

/// One side as the head sees it: a lead-in gap, then for each block a start
/// mark, the block, a CRC (reported good by the drive) and a gap.
fn surface(side: &[u8]) -> Vec<u8> {
    let mut out = vec![0; LEAD_IN];
    let (mut i, mut file_size) = (0, 0);
    while i < side.len() {
        let len = match side[i] {
            1 => 56,
            2 => 2,
            3 => 16,
            4 => 1 + file_size,
            _ => break,
        };
        let block = &side[i..(i + len).min(side.len())];
        if block[0] == 3 && block.len() >= 15 {
            file_size = usize::from(block[13]) | usize::from(block[14]) << 8;
        }
        out.push(0x80);
        out.extend_from_slice(block);
        out.extend_from_slice(&[0x4d, 0x62]);
        out.resize(out.len() + BLOCK_GAP, 0);
        i += len;
    }
    out
}

/// Build the console-side description and the board for a disk image.
pub fn load(image: &[u8], bios: &[u8]) -> Result<(RomInfo, Box<dyn Mapper>), String> {
    if bios.len() != 0x2000 {
        return Err(format!("The FDS BIOS (disksys.rom) must be 8192 bytes, not {}", bios.len()));
    }
    let sides = disk_sides(image)?;
    let mut crc = Crc32::new();
    crc.update(image);
    let info = RomInfo {
        mapper: 20,
        submapper: 0,
        mirroring: Mirroring::Horizontal,
        battery: false,
        trainer: None,
        prg_rom: bios.to_vec(),
        chr_rom: Vec::new(),
        prg_ram_size: 0x8000,
        prg_nvram_size: 0,
        chr_ram_size: 0x2000,
        chr_nvram_size: 0,
        timing: Timing::Ntsc,
        console_type: ConsoleType::Nes,
        nes2: false,
        misc_rom: Vec::new(),
        crc32: crc.finish(),
        warnings: Vec::new(),
    };
    let fds = Fds::new(&info, &sides);
    Ok((info, Box::new(fds)))
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Fds {
    base: CartBase,
    /// Every side's surface, each padded to `side_len`. Games save by
    /// writing here; it persists as the board's battery data.
    disk: Vec<u8>,
    side_len: usize,
    sides: usize,
    inserted: Option<usize>,
    /// Side to insert and the cycles until it is in.
    pending: Option<(usize, u32)>,
    auto_swap: bool,
    /// Cycles since the CPU last read or wrote disk data; `IDLE_CYCLES`
    /// arms a swap.
    idle: u32,
    /// The inserted side has delivered data. Only then can a later wait be
    /// for another side (the BIOS also polls `$4032` while it boots).
    read_since_insert: bool,

    timer_reload: u16,
    timer: u16,
    timer_enabled: bool,
    timer_repeat: bool,
    timer_irq: bool,
    disk_io: bool,
    sound_io: bool,

    motor: bool,
    transfer_reset: bool,
    read_mode: bool,
    crc_control: bool,
    ready: bool,
    disk_irq_enabled: bool,
    disk_irq: bool,
    transferred: bool,
    write_data: u8,
    read_data: u8,
    end_of_head: bool,
    scanning: bool,
    gap_ended: bool,
    position: usize,
    delay: u32,
    ext_out: u8,

    audio: FdsAudio,
}

impl Fds {
    fn new(info: &RomInfo, sides: &[&[u8]]) -> Self {
        let surfaces: Vec<Vec<u8>> = sides.iter().map(|side| surface(side)).collect();
        let side_len = surfaces.iter().map(Vec::len).max().unwrap_or(0).max(LEAD_IN + SIDE_BYTES);
        let mut disk = Vec::with_capacity(side_len * sides.len());
        for mut s in surfaces {
            s.resize(side_len, 0);
            disk.extend(s);
        }
        let mut fds = Fds {
            base: CartBase::new(info),
            disk,
            side_len,
            sides: sides.len(),
            inserted: Some(0),
            pending: None,
            auto_swap: true,
            idle: 0,
            read_since_insert: false,
            timer_reload: 0,
            timer: 0,
            timer_enabled: false,
            timer_repeat: false,
            timer_irq: false,
            disk_io: false,
            sound_io: false,
            motor: false,
            transfer_reset: false,
            read_mode: true,
            crc_control: false,
            ready: false,
            disk_irq_enabled: false,
            disk_irq: false,
            transferred: false,
            write_data: 0,
            read_data: 0,
            end_of_head: true,
            scanning: false,
            gap_ended: false,
            position: 0,
            delay: 0,
            ext_out: 0,
            audio: FdsAudio::default(),
        };
        fds.power_on();
        fds
    }

    fn power_on(&mut self) {
        self.inserted = Some(0);
        self.pending = None;
        self.idle = 0;
        self.read_since_insert = false;
        self.timer_reload = 0;
        self.timer = 0;
        self.timer_enabled = false;
        self.timer_repeat = false;
        self.timer_irq = false;
        self.disk_io = false;
        self.sound_io = false;
        self.motor = false;
        self.transfer_reset = false;
        self.read_mode = true;
        self.crc_control = false;
        self.ready = false;
        self.disk_irq_enabled = false;
        self.disk_irq = false;
        self.transferred = false;
        self.write_data = 0;
        self.read_data = 0;
        self.end_of_head = true;
        self.scanning = false;
        self.gap_ended = false;
        self.position = 0;
        self.delay = 0;
        self.ext_out = 0;
        self.audio = FdsAudio::default();
        self.base.prg_ram.fill(0);
        self.base.set_mirroring(Mirroring::Vertical);
    }

    /// Bytes 15-24 of a side's disk info block: maker, game name and type,
    /// revision, side, disk number, disk type and an unused byte.
    fn header(&self, side: usize) -> &[u8] {
        let start = side * self.side_len + LEAD_IN + 1 + 15;
        &self.disk[start..start + 10]
    }

    fn clock_drive(&mut self) {
        if let Some((side, cycles)) = self.pending {
            if cycles == 0 {
                self.inserted = Some(side);
                self.pending = None;
                self.idle = 0;
                        self.read_since_insert = false;
            } else {
                self.pending = Some((side, cycles - 1));
            }
        }
        let Some(side) = self.inserted else {
            self.end_of_head = true;
            self.scanning = false;
            return;
        };
        if !self.motor {
            self.end_of_head = true;
            self.scanning = false;
            return;
        }
        if self.transfer_reset && !self.scanning {
            return;
        }
        if self.end_of_head {
            self.delay = REWIND_CYCLES;
            self.end_of_head = false;
            self.position = 0;
            self.gap_ended = false;
            return;
        }
        if self.delay > 0 {
            self.delay -= 1;
            return;
        }
        self.scanning = true;
        let mut irq = self.disk_irq_enabled;
        let at = side * self.side_len + self.position;
        if self.read_mode {
            let data = self.disk[at];
            if !self.ready {
                self.gap_ended = false;
            } else if data != 0 && !self.gap_ended {
                // The start mark ends the gap. It is not a data byte.
                self.gap_ended = true;
                irq = false;
            }
            if self.gap_ended {
                self.transferred = true;
                self.read_data = data;
                self.disk_irq |= irq;
            }
        } else {
            let mut data = 0;
            if !self.crc_control {
                self.transferred = true;
                data = self.write_data;
                self.disk_irq |= irq;
            }
            if !self.ready {
                data = 0;
            }
            // The write head trails the read position by two bytes.
            if self.position >= 2 {
                self.disk[at - 2] = data;
            }
            self.gap_ended = false;
        }
        self.position += 1;
        if self.position >= self.side_len {
            self.motor = false;
        } else {
            self.delay = BYTE_CYCLES;
        }
    }

    fn eject_then_insert(&mut self, side: Option<usize>) {
        self.inserted = None;
        self.pending = side.filter(|&s| s < self.sides).map(|s| (s, SWAP_CYCLES));
    }

    fn read_register(&mut self, addr: u16, open_bus: u8) -> u8 {
        match addr {
            0x4030 => {
                let value = (open_bus & 0x2c)
                    | u8::from(self.timer_irq)
                    | u8::from(self.transferred) << 1
                    | u8::from(self.end_of_head) << 6;
                self.transferred = false;
                self.timer_irq = false;
                self.disk_irq = false;
                value
            }
            0x4031 => {
                self.transferred = false;
                self.disk_irq = false;
                self.idle = 0;
                        self.read_since_insert = true;
                self.read_data
            }
            0x4032 => {
                // A game waiting for another side polls here with the drive
                // idle. Automatic mode ejects the disk and inserts the next
                // side. If the game asks through the BIOS header check, the
                // hook then picks the right side; games that check the
                // header themselves reach it by turning through the sides.
                if self.auto_swap
                    && self.sides > 1
                    && self.pending.is_none()
                    && self.read_since_insert
                    && self.idle >= IDLE_CYCLES
                {
                    self.eject_then_insert(self.inserted.map(|side| (side + 1) % self.sides));
                }
                let out = self.inserted.is_none();
                (open_bus & 0xf8) | u8::from(out) | u8::from(out || !self.scanning) << 1 | u8::from(out) << 2
            }
            0x4033 => 0x80 | (self.ext_out & 0x7f),
            _ => open_bus,
        }
    }
}

impl Mapper for Fds {
    fn base(&self) -> &CartBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut CartBase {
        &mut self.base
    }
    fn name(&self) -> &'static str {
        "FDS"
    }

    fn cpu_read(&mut self, addr: u16, open_bus: u8) -> u8 {
        match addr {
            0x4030..=0x4033 if self.disk_io => self.read_register(addr, open_bus),
            0x4040..=0x4097 if self.sound_io => self.audio.read(addr, open_bus),
            0x6000..=0xdfff => self.base.prg_ram[usize::from(addr - 0x6000)],
            0xe000..=0xffff => self.base.prg_rom[usize::from(addr - 0xe000)],
            _ => open_bus,
        }
    }

    fn cpu_peek(&self, addr: u16) -> u8 {
        match addr {
            0x6000..=0xdfff => self.base.prg_ram[usize::from(addr - 0x6000)],
            0xe000..=0xffff => self.base.prg_rom[usize::from(addr - 0xe000)],
            _ => 0,
        }
    }

    fn cpu_write(&mut self, addr: u16, value: u8) {
        match addr {
            0x4020 => self.timer_reload = (self.timer_reload & 0xff00) | u16::from(value),
            0x4021 => self.timer_reload = (self.timer_reload & 0x00ff) | u16::from(value) << 8,
            0x4022 => {
                self.timer_repeat = value & 1 != 0;
                self.timer_enabled = value & 2 != 0 && self.disk_io;
                if self.timer_enabled {
                    self.timer = self.timer_reload;
                } else {
                    self.timer_irq = false;
                }
            }
            0x4023 => {
                self.disk_io = value & 1 != 0;
                self.sound_io = value & 2 != 0;
                if !self.disk_io {
                    self.timer_enabled = false;
                    self.timer_irq = false;
                    self.disk_irq = false;
                }
            }
            0x4024 if self.disk_io => {
                self.idle = 0;
                        self.write_data = value;
                self.transferred = false;
                self.disk_irq = false;
            }
            0x4025 if self.disk_io => {
                self.motor = value & 0x01 != 0;
                self.transfer_reset = value & 0x02 != 0;
                self.read_mode = value & 0x04 != 0;
                self.base.set_mirroring(if value & 0x08 != 0 { Mirroring::Horizontal } else { Mirroring::Vertical });
                self.crc_control = value & 0x10 != 0;
                self.ready = value & 0x40 != 0;
                self.disk_irq_enabled = value & 0x80 != 0;
                self.disk_irq = false;
            }
            0x4026 if self.disk_io => self.ext_out = value,
            0x4040..=0x4097 if self.sound_io => self.audio.write(addr, value),
            0x6000..=0xdfff => self.base.prg_ram[usize::from(addr - 0x6000)] = value,
            _ => {}
        }
    }

    fn cpu_clock(&mut self) {
        self.idle = self.idle.saturating_add(1);
        if self.timer_enabled {
            if self.timer == 0 {
                self.timer_irq = true;
                self.timer = self.timer_reload;
                self.timer_enabled = self.timer_repeat;
            } else {
                self.timer -= 1;
            }
        }
        self.clock_drive();
        self.audio.clock();
    }

    fn irq(&self) -> bool {
        self.timer_irq || self.disk_irq
    }

    fn audio_output(&self) -> f32 {
        self.audio.output()
    }

    fn reset(&mut self, soft: bool) {
        // The console's reset line does not reach the RAM adapter.
        if !soft {
            self.power_on();
        }
    }

    fn battery_ram(&self) -> Option<&[u8]> {
        Some(&self.disk)
    }

    fn load_battery_ram(&mut self, data: &[u8]) {
        if data.len() == self.disk.len() {
            self.disk.copy_from_slice(data);
        }
    }

    fn disk_sides(&self) -> usize {
        self.sides
    }

    fn disk_inserted(&self) -> Option<usize> {
        self.inserted.or(self.pending.map(|(side, _)| side))
    }

    fn insert_disk(&mut self, side: Option<usize>) {
        self.eject_then_insert(side);
    }

    fn set_auto_disk(&mut self, on: bool) {
        self.auto_swap = on;
    }

    fn bios_hook_address(&self) -> Option<u16> {
        Some(BIOS_CHECK_DISK_HEADER)
    }

    fn bios_hook(&mut self, request: &[u8; 10]) {
        if !self.auto_swap || self.inserted.is_none() {
            return;
        }
        let mut matches = (0..self.sides).filter(|&side| {
            self.header(side).iter().zip(request).all(|(&have, &want)| want == 0xff || have == want)
        });
        // Several matches (some unlicensed disks reuse headers): leave it.
        if let (Some(side), None) = (matches.next(), matches.next()) {
            self.inserted = Some(side);
        }
    }

    crate::mapper::impl_mapper_state!();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A two-sided disk: each side has the info block, a file count of 1, a
    /// file header and a 3-byte file, and a header naming its side.
    fn image() -> Vec<u8> {
        let mut out = b"FDS\x1a\x02".to_vec();
        out.resize(16, 0);
        for side in 0..2u8 {
            let mut s = vec![1u8];
            s.extend_from_slice(b"*NINTENDO-HVC*");
            s.extend_from_slice(&[0x01, b'T', b'S', b'T', b' ', 0, side, 0, 0, 0]);
            s.resize(56, 0);
            s.extend_from_slice(&[2, 1]);
            let mut header = vec![3, 0, 0];
            header.extend_from_slice(b"FILE0000");
            header.extend_from_slice(&[0x00, 0x60, 3, 0, 0]);
            s.extend(header);
            s.extend_from_slice(&[4, 0xa0 + side, 0xb0, 0xc0]);
            s.resize(SIDE_BYTES, 0);
            out.extend(s);
        }
        out
    }

    fn drive() -> Fds {
        let disk = image();
        let (info, _) = load(&disk, &[0; 0x2000]).unwrap();
        let mut fds = Fds::new(&info, &disk_sides(&disk).unwrap());
        fds.cpu_write(0x4023, 0x83);
        fds
    }

    /// Read bytes the way the BIOS does: motor on, read mode, wait for each
    /// transfer flag.
    fn read_bytes(fds: &mut Fds, n: usize) -> Vec<u8> {
        fds.cpu_write(0x4025, 0x2e); // reset transfer, read, horizontal
        fds.cpu_write(0x4025, 0x2d); // motor on, read
        fds.cpu_write(0x4025, 0x6d); // + ready: wait for the start mark
        let mut out = Vec::new();
        let mut cycles = 0;
        while out.len() < n && cycles < 2_000_000 {
            fds.cpu_clock();
            cycles += 1;
            if fds.cpu_read(0x4030, 0) & 2 != 0 {
                out.push(fds.cpu_read(0x4031, 0));
            }
        }
        out
    }

    #[test]
    fn images_split_into_sides_and_surfaces_get_gaps_marks_and_crcs() {
        let disk = image();
        let sides = disk_sides(&disk).unwrap();
        assert_eq!(sides.len(), 2);
        assert!(is_disk_image(&image()) && is_disk_image(&image()[16..]) && !is_disk_image(b"NES\x1a"));
        let surface = surface(sides[0]);
        assert!(surface[..LEAD_IN].iter().all(|&b| b == 0));
        assert_eq!(&surface[LEAD_IN..LEAD_IN + 2], &[0x80, 1]);
        // Info block, CRC, gap, then the file count block.
        let count = LEAD_IN + 1 + 56 + 2 + BLOCK_GAP;
        assert_eq!(&surface[count..count + 3], &[0x80, 2, 1]);
        // The data block's length comes from the header's size field.
        let data = count + 3 + 2 + BLOCK_GAP + 1 + 16 + 2 + BLOCK_GAP;
        assert_eq!(&surface[data..data + 7], &[0x80, 4, 0xa0, 0xb0, 0xc0, 0x4d, 0x62]);
    }

    #[test]
    fn the_drive_delivers_bytes_every_149_cycles_after_the_start_mark() {
        let mut fds = drive();
        assert_eq!(fds.cpu_read(0x4032, 0) & 7, 2, "inserted, not ready while stopped");
        // The start mark sets the transfer flag too (without an IRQ).
        let bytes = read_bytes(&mut fds, 16);
        assert_eq!(&bytes[..2], &[0x80, 1]);
        assert_eq!(&bytes[2..16], b"*NINTENDO-HVC*");
        assert_eq!(fds.cpu_read(0x4032, 0) & 7, 0, "ready while scanning");
        // Timing: count cycles between two transfers.
        let mut gap = 0;
        while fds.cpu_read(0x4030, 0) & 2 == 0 {
            fds.cpu_clock();
            gap += 1;
        }
        assert!((148..=150).contains(&gap), "{gap}");
        // With $4025 bit 7 the transfer raises an IRQ; reading $4031 clears it.
        fds.cpu_write(0x4025, 0xed);
        while !fds.irq() {
            fds.cpu_clock();
        }
        fds.cpu_read(0x4031, 0);
        assert!(!fds.irq());
    }

    #[test]
    fn the_timer_counts_cpu_cycles_and_repeats_when_asked() {
        let mut fds = drive();
        fds.cpu_write(0x4020, 99);
        fds.cpu_write(0x4021, 0);
        fds.cpu_write(0x4022, 3);
        let mut fired = Vec::new();
        for cycle in 0..400 {
            fds.cpu_clock();
            if fds.irq() {
                fired.push(cycle);
                fds.cpu_read(0x4030, 0);
            }
        }
        assert_eq!(fired, [99, 199, 299, 399]);
        fds.cpu_write(0x4022, 2); // one shot
        for _ in 0..1000 {
            fds.cpu_clock();
        }
        assert!(fds.irq());
        fds.cpu_read(0x4030, 0);
        for _ in 0..1000 {
            fds.cpu_clock();
        }
        assert!(!fds.irq());
    }

    #[test]
    fn the_bios_header_check_inserts_the_side_the_game_asks_for() {
        let mut fds = drive();
        assert_eq!(fds.disk_inserted(), Some(0));
        // Maker 1, "TST ", any revision, side 1, any disk number...
        fds.bios_hook(&[0x01, b'T', b'S', b'T', b' ', 0xff, 1, 0xff, 0xff, 0xff]);
        assert_eq!(fds.disk_inserted(), Some(1));
        assert_eq!(read_bytes(&mut fds, 23)[22], 1, "side byte of side B");
        // Ambiguous (wildcard side) or switched off: nothing changes.
        fds.bios_hook(&[0xff; 10]);
        assert_eq!(fds.disk_inserted(), Some(1));
        fds.set_auto_disk(false);
        fds.bios_hook(&[0x01, b'T', b'S', b'T', b' ', 0xff, 0, 0xff, 0xff, 0xff]);
        assert_eq!(fds.disk_inserted(), Some(1));
        // A manual swap leaves the drive empty for a while.
        fds.insert_disk(Some(0));
        assert_eq!(fds.cpu_read(0x4032, 0) & 1, 1);
        for _ in 0..=SWAP_CYCLES {
            fds.cpu_clock();
        }
        assert_eq!(fds.cpu_read(0x4032, 0) & 1, 0);
        assert_eq!(fds.disk_inserted(), Some(0));
    }

    #[test]
    fn a_game_waiting_on_the_drive_status_gets_the_next_side_but_a_booting_one_does_not() {
        let mut fds = drive();
        // Nothing read yet, one status check per frame: never ejected.
        for _ in 0..200 {
            for _ in 0..29780 {
                fds.cpu_clock();
            }
            assert_eq!(fds.cpu_read(0x4032, 0) & 1, 0);
        }
        // Nothing read from this side yet (as while the BIOS boots): kept.
        for _ in 0..5000 {
            assert_eq!(fds.cpu_read(0x4032, 0) & 1, 0);
        }
        // After reading it, a waiting loop: ejected, then back after a swap's time.
        read_bytes(&mut fds, 2);
        fds.cpu_write(0x4025, 0x2e);
        for _ in 0..IDLE_CYCLES {
            fds.cpu_clock();
        }
        let mut ejected = false;
        for _ in 0..5000 {
            fds.cpu_clock();
            ejected |= fds.cpu_read(0x4032, 0) & 1 != 0;
        }
        assert!(ejected);
        for _ in 0..=SWAP_CYCLES {
            fds.cpu_clock();
        }
        assert_eq!(fds.cpu_read(0x4032, 0) & 1, 0);
        assert_eq!(fds.disk_inserted(), Some(1), "the next side");
        // Nothing read from the new side yet: no further swaps.
        for _ in 0..IDLE_CYCLES + 5000 {
            fds.cpu_clock();
        }
        assert_eq!(fds.cpu_read(0x4032, 0) & 1, 0);
        // Single-sided disks are never swapped.
        let mut one = drive();
        one.sides = 1;
        for _ in 0..IDLE_CYCLES {
            one.cpu_clock();
        }
        for _ in 0..5000 {
            assert_eq!(one.cpu_read(0x4032, 0) & 1, 0);
        }
    }

    #[test]
    fn writes_land_on_the_disk_and_persist_as_battery_data() {
        let mut fds = drive();
        let before = fds.battery_ram().unwrap().to_vec();
        read_bytes(&mut fds, 3);
        fds.cpu_write(0x4025, 0x69); // write mode, motor on, ready
        for _ in 0..10 {
            fds.cpu_write(0x4024, 0x5a);
            let mut n = 0;
            while fds.cpu_read(0x4030, 0) & 2 == 0 && n < 1000 {
                fds.cpu_clock();
                n += 1;
            }
        }
        let after = fds.battery_ram().unwrap().to_vec();
        assert!(after.iter().filter(|&&b| b == 0x5a).count() >= 8);
        let mut other = drive();
        other.load_battery_ram(&after);
        assert_eq!(other.battery_ram().unwrap(), &after[..]);
        other.load_battery_ram(&before[..100]); // wrong size: ignored
        assert_eq!(other.battery_ram().unwrap(), &after[..]);
    }
}
