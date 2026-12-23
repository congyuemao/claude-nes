//! Automatic side changes follow the drive polls and BIOS header checks.

use super::{image::LEAD_IN, Fds};

// Automatic disk changes, as in Mesen2 (Core/NES/Mappers/FDS/Fds.cpp), in
// frames. The head reaching the end of a side means the BIOS searched it for
// a file that is not there, so the game may want another side. If the game
// then keeps checking `$4032`, the disk comes out and side A goes back in;
// the BIOS header check then inserts the side the game asks for.
pub(super) const ARM_FRAMES: u32 = 77;
pub(super) const EMPTY_FRAMES: u32 = 77;
/// If the header check has not run this long after side A went back in,
/// try again (re-armed with `RETRY_FRAMES`).
const RESTART_FRAMES: u32 = 200;
const RETRY_FRAMES: u32 = 34;
/// More than this many `$4032` reads, each within `CHECK_GAP` frames of the
/// previous one.
pub(super) const SUCCESSIVE_CHECKS: u32 = 20;
const CHECK_GAP: u32 = 100;

impl Fds {
    /// Bytes 15-24 of a side's disk info block: maker, game name and type,
    /// revision, side, disk number, disk type and an unused byte.
    fn header(&self, side: usize) -> &[u8] {
        let start = side * self.side_len + LEAD_IN + 1 + 15;
        &self.disk[start..start + 10]
    }

    pub(super) fn cancel_swap(&mut self) {
        self.eject_in = None;
        self.insert_in = None;
        self.restart_in = None;
        self.last_check = 0;
        self.checks = 0;
    }

    pub(super) fn poll_drive(&mut self) {
        if self.auto_swap && !self.auto_disabled && self.sides > 1 {
            self.checks = if self.frame.wrapping_sub(self.last_check) < CHECK_GAP {
                self.checks.saturating_add(1)
            } else {
                0
            };
            self.last_check = self.frame;
            if self.checks > SUCCESSIVE_CHECKS && self.eject_in == Some(0) && self.insert_in.is_none() {
                self.last_check = 0;
                self.checks = 0;
                self.insert_in = Some(EMPTY_FRAMES);
                self.inserted = None;
                self.pending = None;
            }
        }
    }

    pub(super) fn count_frame(&mut self) {
        if !self.auto_swap || self.auto_disabled {
            return;
        }
        if let Some(n @ 1..) = self.eject_in {
            self.eject_in = Some(n - 1);
        } else if let Some(n @ 1..) = self.insert_in {
            self.insert_in = Some(n - 1);
            if n == 1 {
                if self.inserted.is_none() && self.pending.is_none() {
                    self.inserted = Some(0);
                }
                self.restart_in = Some(RESTART_FRAMES);
            }
        } else if let Some(n @ 1..) = self.restart_in {
            self.restart_in = Some(n - 1);
            if n == 1 {
                self.eject_in = Some(RETRY_FRAMES);
                self.insert_in = None;
            }
        }
    }

    pub(super) fn check_header(&mut self, request: &[u8; 10]) {
        if !self.auto_swap || self.auto_disabled {
            return;
        }
        let matching: Vec<usize> = (0..self.sides)
            .filter(|&side| self.header(side).iter().zip(request).all(|(&have, &want)| want == 0xff || have == want))
            .collect();
        match matching[..] {
            [side] => {
                self.inserted = Some(side);
                self.pending = None;
            }
            // Several matches (some unlicensed disks reuse headers): stop.
            [_, _, ..] => self.auto_disabled = true,
            [] => {}
        }
        // No further changes until the disk has actually been read.
        self.insert_in = None;
        self.restart_in = None;
    }
}
