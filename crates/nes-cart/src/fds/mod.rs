//! Famicom Disk System: the RAM adapter (32 KiB PRG RAM at `$6000-$DFFF`,
//! 8 KiB CHR RAM, the 8 KiB BIOS ROM at `$E000`, a CPU-cycle timer IRQ),
//! its disk drive and its sound channel. See the NESdev wiki, "Family
//! Computer Disk System", "FDS disk format" and "FDS BIOS".
//!
//! The image decoder restores gaps and CRCs. The drive clocks one byte
//! every 149 CPU cycles. Automatic side changes (`swap`) work from drive polls,
//! BIOS calls and the console's help, apart from the RAM adapter below.

mod audio;
mod drive;
mod image;
mod swap;
#[cfg(test)]
mod tests;

use audio::FdsAudio;
use drive::Drive;
use swap::{ASK_FRAMES, LONG_EMPTY_FRAMES, PAUSE_FRAMES};
pub use image::{can_be_bios, is_disk_image, load};

use crate::{BatteryFit, CartBase, Mapper, Mirroring, RomInfo};

/// The BIOS routine that compares the inserted side's header with the 10
/// bytes the game asks for (pointer in `$00/$01`, `$FF` matches anything).
const BIOS_CHECK_DISK_HEADER: u16 = 0xe445;
/// A disk turned over by hand is out of the drive this long (about a second).
const SWAP_CYCLES: u32 = 1_800_000;
const FRAME_CYCLES: u32 = 29_780;
const MAX_EMPTY_CYCLES: u32 = (LONG_EMPTY_FRAMES + 1) * FRAME_CYCLES;
/// More than any change has in `pending` now.
const OLD_PENDING: u32 = SWAP_CYCLES + 1;

#[derive(serde::Serialize, serde::Deserialize, Clone)]
pub struct Fds {
    base: CartBase,
    /// Every side's surface, each padded to `side_len`. Games save by
    /// writing here; it persists as the board's battery data.
    disk: Vec<u8>,
    side_len: usize,
    sides: usize,
    /// Which game the image has on each side. `disk` may change.
    #[serde(skip)]
    labels: Vec<Option<[u8; 4]>>,
    /// Versions up to v0.4.0 only saw the sides before the first one that
    /// can't be read. If there is one: how many, their `side_len`, and the
    /// disk as it is in the image.
    #[serde(skip)]
    old_layout: Option<(usize, usize, Vec<u8>)>,
    inserted: Option<usize>,
    /// Side to insert and the cycles until it is in.
    pending: Option<(usize, u32)>,
    auto_swap: bool,
    /// Set by versions that gave up automatic changes for good when a header
    /// check fitted several sides. Only holds its place in save states.
    auto_disabled: bool,
    frame: u32,
    frame_clock: u32,
    /// Set once the head has reached the end of a side, so that the game may
    /// want another. (Older versions counted frames here.)
    searched: Option<u32>,
    /// The number of the attempt while the game has not gone for a disk that
    /// was changed automatically. (In older versions, with an empty drive and
    /// nothing pending: frames until side A goes back in.)
    attempt: Option<u32>,
    /// Frames until the next question whether the game waits for another
    /// side; more than `PAUSE_FRAMES` while there is one. With the drive empty:
    /// frames until the time in `pending` begins.
    next_question: Option<u32>,
    last_check: u32,
    checks: u32,
    #[serde(skip)]
    reads: swap::Reads,
    /// The drive is empty because the player wants it so.
    #[serde(skip)]
    by_hand: bool,
    /// The side the game waits for, if the question had that answer.
    #[serde(skip)]
    wanted: Option<usize>,
    /// This is the copy in which the answer is being found.
    #[serde(skip)]
    trial: Option<swap::Trial>,

    timer: Timer,
    /// `$4023`: disk and sound registers enabled.
    disk_io: bool,
    sound_io: bool,
    drive: Drive,
    /// `$4026`, the expansion connector's outputs.
    ext_out: u8,

    audio: FdsAudio,
}

/// The CPU-cycle timer at `$4020-$4022`. (Field order is part of the save state.)
#[derive(serde::Serialize, serde::Deserialize, Default, Clone)]
struct Timer {
    reload: u16,
    count: u16,
    enabled: bool,
    repeat: bool,
    irq: bool,
}

impl Timer {
    fn clock(&mut self) {
        if self.enabled {
            if self.count == 0 {
                self.irq = true;
                self.count = self.reload;
                self.enabled = self.repeat;
            } else {
                self.count -= 1;
            }
        }
    }
}

impl Fds {
    fn new(info: &RomInfo, sides: &[&[u8]]) -> Result<Self, String> {
        let (disk, side_len) = image::expand(sides)?;
        let old_layout = match sides.iter().position(|side| side.is_empty()) {
            Some(gap) => Some((gap, image::expand(&sides[..gap])?.1, disk.clone())),
            None => None,
        };
        let mut fds = Fds {
            old_layout,
            base: CartBase::new(info),
            labels: disk.chunks(side_len).map(image::label).collect(),
            disk,
            side_len,
            sides: sides.len(),
            inserted: Some(0),
            pending: None,
            auto_swap: true,
            auto_disabled: false,
            frame: 0,
            frame_clock: 0,
            searched: None,
            attempt: None,
            next_question: None,
            last_check: 0,
            checks: 0,
            reads: swap::Reads::default(),
            by_hand: false,
            wanted: None,
            trial: None,
            timer: Timer::default(),
            disk_io: false,
            sound_io: false,
            drive: Drive::default(),
            ext_out: 0,
            audio: FdsAudio::default(),
        };
        fds.power_on();
        Ok(fds)
    }

    fn power_on(&mut self) {
        self.inserted = Some(0);
        self.pending = None;
        self.by_hand = false;
        self.cancel_swap();
        self.timer = Timer::default();
        self.disk_io = false;
        self.sound_io = false;
        self.drive = Drive::default();
        self.ext_out = 0;
        self.audio = FdsAudio::default();
        self.base.prg_ram.fill(0);
        self.base.set_mirroring(Mirroring::Vertical);
    }

    /// Take the sides from what an older version saved of a damaged image.
    fn take_old_disk(&mut self, data: &[u8]) -> bool {
        let Some((sides, side_len, _)) = self.old_layout else { return false };
        if data.len() != sides * side_len {
            return false;
        }
        for (to, from) in self.disk.chunks_mut(self.side_len).zip(data.chunks(side_len)) {
            to[..side_len].copy_from_slice(from);
            to[side_len..].fill(0);
        }
        true
    }

    fn restore(&mut self, live: &Self) -> Result<(), String> {
        self.labels.clone_from(&live.labels);
        self.old_layout.clone_from(&live.old_layout);
        if let Some((sides, side_len, image)) = &live.old_layout {
            if (self.sides, self.side_len) == (*sides, *side_len) {
                let old = std::mem::replace(&mut self.disk, image.clone());
                (self.sides, self.side_len) = (live.sides, live.side_len);
                if !self.take_old_disk(&old) {
                    return Err("Invalid FDS disk".into());
                }
            }
        }
        if self.disk.len() != live.disk.len()
            || self.side_len != live.side_len || self.sides != live.sides
            || self.inserted.is_some_and(|s| s >= self.sides)
            || self.pending.is_some_and(|(s, n)| s >= self.sides || n > MAX_EMPTY_CYCLES)
            || self.inserted.is_some() && self.pending.is_some()
            || self.drive.position > self.side_len
            || self.drive.delay > drive::REWIND_CYCLES
            || self.frame_clock >= FRAME_CYCLES
        {
            return Err("Invalid FDS disk or drive state".into());
        }
        // Older states can be between the last transfer and the next motor check.
        if self.drive.position == self.side_len {
            self.drive.end_of_head = true;
            self.drive.scanning = false;
        }
        self.by_hand = self.inserted.is_none() && self.attempt.is_none();
        // Older versions kept the drive empty in another way, and could give up
        // on a disk for good.
        if self.inserted.is_none() && self.pending.is_none() {
            match self.attempt.take() {
                Some(0) => self.pending = Some((0, 0)),
                Some(frames) => self.goes_in_after(0, frames.min(LONG_EMPTY_FRAMES)),
                None => {}
            }
        }
        // For a while all of a change was in `pending`. That is the first of the
        // frames after it, which are whole ones, that the disk goes in with.
        if let Some((side, cycles @ OLD_PENDING..)) = self.pending {
            self.goes_in_after(side, (cycles + 1 + self.frame_clock).div_ceil(FRAME_CYCLES));
        }
        // The rest of a change is never longer than that.
        if self.pending.is_some() {
            self.next_question = self.next_question.filter(|&frames| frames <= LONG_EMPTY_FRAMES);
        }
        self.auto_disabled = false;
        self.audio.validate()
    }

    fn read_register(&mut self, addr: u16, open_bus: u8) -> u8 {
        match addr {
            0x4030 => {
                let value = (open_bus & 0x2c)
                    | u8::from(self.timer.irq)
                    | u8::from(self.drive.transferred) << 1
                    | u8::from(self.drive.end_of_head) << 6;
                self.drive.transferred = false;
                self.timer.irq = false;
                self.drive.irq = false;
                value
            }
            0x4031 => {
                self.drive.transferred = false;
                self.drive.irq = false;
                self.drive.read_data
            }
            0x4032 => {
                self.poll_drive();
                let out = self.inserted.is_none();
                (open_bus & 0xf8) | u8::from(out) | u8::from(out || !self.drive.scanning) << 1 | u8::from(out) << 2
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
    fn hooks(&self) -> crate::Hooks {
        crate::Hooks { ppu_bus_address: false, ppu: crate::PpuSync::Loose, ..crate::Hooks::ALL }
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
            0x4020 => self.timer.reload = (self.timer.reload & 0xff00) | u16::from(value),
            0x4021 => self.timer.reload = (self.timer.reload & 0x00ff) | u16::from(value) << 8,
            0x4022 => {
                self.timer.repeat = value & 1 != 0;
                self.timer.enabled = value & 2 != 0 && self.disk_io;
                if self.timer.enabled {
                    self.timer.count = self.timer.reload;
                } else {
                    self.timer.irq = false;
                }
            }
            0x4023 => {
                self.disk_io = value & 1 != 0;
                self.sound_io = value & 2 != 0;
                if !self.disk_io {
                    self.timer.enabled = false;
                    self.timer.irq = false;
                    self.drive.irq = false;
                }
            }
            0x4024 if self.disk_io => {
                self.drive.write_data = value;
                self.drive.transferred = false;
                self.drive.irq = false;
            }
            0x4025 if self.disk_io => {
                self.drive.motor = value & 0x01 != 0;
                self.drive.transfer_reset = value & 0x02 != 0;
                self.drive.read_mode = value & 0x04 != 0;
                self.base.set_mirroring(if value & 0x08 != 0 { Mirroring::Horizontal } else { Mirroring::Vertical });
                self.drive.crc_control = value & 0x10 != 0;
                self.drive.ready = value & 0x40 != 0;
                self.drive.irq_enabled = value & 0x80 != 0;
                self.drive.irq = false;
            }
            0x4026 if self.disk_io => self.ext_out = value,
            0x4040..=0x4097 if self.sound_io => self.audio.write(addr, value),
            0x6000..=0xdfff => self.base.prg_ram[usize::from(addr - 0x6000)] = value,
            _ => {}
        }
    }

    fn cpu_clock(&mut self) {
        self.frame_clock += 1;
        if self.frame_clock >= FRAME_CYCLES {
            self.frame_clock = 0;
            self.frame = self.frame.wrapping_add(1);
            self.count_frame();
        }
        self.timer.clock();
        self.clock_drive();
        self.audio.clock();
    }

    fn irq(&self) -> bool {
        self.timer.irq || self.drive.irq
    }

    fn audio_output(&self) -> f32 {
        self.audio.output()
    }

    fn reset(&mut self, soft: bool) {
        if soft {
            // The console's reset line does not reach the RAM adapter.
            self.forget_the_game();
        } else {
            self.power_on();
        }
    }

    fn battery_ram(&self) -> Option<&[u8]> {
        Some(&self.disk)
    }

    /// A disk image is all or nothing: part of one is a damaged disk, unless
    /// it is the part that older versions saw.
    fn load_battery_ram(&mut self, data: &[u8]) -> BatteryFit {
        let fit = if data.len() == self.disk.len() {
            crate::mapper::copy_battery(&mut self.disk, data)
        } else if self.take_old_disk(data) {
            BatteryFit::Partial
        } else {
            return BatteryFit::Refused;
        };
        // The game has been reading or writing the other disk, and the reset
        // button does not stop the drive: its next byte would go to this one.
        self.drive = Drive::default();
        fit
    }

    /// One side that fits will do: copying programs write to whole sides.
    fn is_battery_of_another_game(&self, data: &[u8]) -> bool {
        let side_len = match &self.old_layout {
            _ if data.len() == self.disk.len() => self.side_len,
            Some((sides, side_len, _)) if data.len() == sides * side_len => *side_len,
            _ => return false,
        };
        let sides = data.chunks(side_len).map(image::label);
        !self.labels.iter().zip(sides).any(|(own, side)| own.is_some() && *own == side)
    }

    fn disk_sides(&self) -> usize {
        self.sides
    }

    fn disk_inserted(&self) -> Option<usize> {
        self.inserted.or(self.pending.map(|(side, _)| side))
    }

    fn insert_disk(&mut self, side: Option<usize>) {
        self.cancel_swap();
        self.inserted = None;
        self.by_hand = true;
        self.pending = side.filter(|&s| s < self.sides).map(|s| (s, SWAP_CYCLES));
    }

    fn set_auto_disk(&mut self, on: bool) {
        self.auto_swap = on;
        if self.pending.is_none() {
            self.next_question = None;
        }
        self.wanted = None;
        self.reads = swap::Reads::default();
    }

    fn disk_question(&self) -> Option<u32> {
        self.question_frames()
    }

    fn restart_disk_question(&mut self) {
        self.next_question = Some(ASK_FRAMES + PAUSE_FRAMES);
    }

    fn copy_board(&self) -> Option<Box<dyn Mapper>> {
        Some(Box::new(self.clone()))
    }

    fn start_disk_trial(&mut self) {
        self.start_trial();
    }

    fn disk_wanted(&self) -> Option<usize> {
        self.side_wanted()
    }

    fn set_disk_wanted(&mut self, side: usize) {
        self.waits_for(side);
    }

    fn bios_hook_address(&self) -> Option<u16> {
        Some(BIOS_CHECK_DISK_HEADER)
    }

    fn bios_hook(&mut self, request: &[u8; 10]) {
        self.check_header(request);
    }

    crate::mapper::impl_mapper_state!(restore);
}
