//! Head movement and byte transfers on the expanded disk surface.

use super::Fds;

/// 96.4 kbit/s: a byte every 149 CPU cycles.
const BYTE_CYCLES: u32 = 149;
/// From the head's return to the outer edge until data passes under it.
pub(super) const REWIND_CYCLES: u32 = 50_000;

/// The drive's `$4024/$4025` controls and the head. (Field order is part of
/// the save state.)
#[derive(serde::Serialize, serde::Deserialize, Clone)]
pub(super) struct Drive {
    pub(super) motor: bool,
    pub(super) transfer_reset: bool,
    pub(super) read_mode: bool,
    pub(super) crc_control: bool,
    pub(super) ready: bool,
    pub(super) irq_enabled: bool,
    pub(super) irq: bool,
    /// A byte was read or written since `$4030`/`$4031`/`$4024` acknowledged the last.
    pub(super) transferred: bool,
    pub(super) write_data: u8,
    pub(super) read_data: u8,
    /// The head is at (or returning to) the outer edge.
    pub(super) end_of_head: bool,
    pub(super) scanning: bool,
    /// The start mark ending the gap before a block has passed.
    gap_ended: bool,
    pub(super) position: usize,
    /// CPU cycles until the next byte (or until the rewound head reaches data).
    pub(super) delay: u32,
}

impl Default for Drive {
    fn default() -> Drive {
        Drive {
            motor: false,
            transfer_reset: false,
            read_mode: true,
            crc_control: false,
            ready: false,
            irq_enabled: false,
            irq: false,
            transferred: false,
            write_data: 0,
            read_data: 0,
            end_of_head: true,
            scanning: false,
            gap_ended: false,
            position: 0,
            delay: 0,
        }
    }
}

impl Fds {
    /// The head is not moving and the game has not asked it to.
    pub(super) fn disk_at_rest(&self) -> bool {
        !self.drive.scanning && (!self.drive.motor || self.drive.transfer_reset)
    }

    pub(super) fn clock_drive(&mut self) {
        if let Some((side, cycles)) = self.pending {
            if !self.pending_runs() {
                // Not yet.
            } else if cycles > 0 {
                self.pending = Some((side, cycles - 1));
            } else if self.may_go_in() {
                self.disk_goes_in(side);
            }
        }
        let Some(side) = self.inserted else {
            self.drive.end_of_head = true;
            self.drive.scanning = false;
            return;
        };
        if !self.drive.motor {
            self.drive.end_of_head = true;
            self.drive.scanning = false;
            return;
        }
        if self.drive.transfer_reset && !self.drive.scanning {
            return;
        }
        if self.drive.end_of_head {
            self.drive.delay = REWIND_CYCLES;
            self.drive.end_of_head = false;
            self.drive.position = 0;
            self.drive.gap_ended = false;
            return;
        }
        if self.drive.delay > 0 {
            self.drive.delay -= 1;
            return;
        }
        if !self.drive.scanning {
            self.drive.scanning = true;
            self.disk_starts();
        }
        self.searched = None;
        let mut irq = self.drive.irq_enabled;
        let at = side * self.side_len + self.drive.position;
        if self.drive.read_mode {
            let data = self.disk[at];
            if !self.drive.ready {
                self.drive.gap_ended = false;
            } else if data != 0 && !self.drive.gap_ended {
                // The start mark ends the gap. It is not a data byte.
                self.drive.gap_ended = true;
                irq = false;
            }
            if self.drive.gap_ended {
                self.drive.transferred = true;
                self.drive.read_data = data;
                self.drive.irq |= irq;
            }
        } else {
            let mut data = 0;
            if !self.drive.crc_control {
                self.drive.transferred = true;
                data = self.drive.write_data;
                self.drive.irq |= irq;
            }
            if !self.drive.ready {
                data = 0;
            }
            self.disk[at] = data;
            self.drive.gap_ended = false;
        }
        self.drive.position += 1;
        if self.drive.position >= self.side_len {
            // A $4025 write can restart the motor later in this same cycle.
            self.drive.end_of_head = true;
            self.drive.scanning = false;
            self.drive.motor = false;
            // The disk copier "Kosodate Gokko" expects an IRQ here (Mesen).
            self.drive.irq |= self.drive.irq_enabled;
            self.searched = Some(0);
        } else {
            self.drive.delay = BYTE_CYCLES;
        }
    }
}
