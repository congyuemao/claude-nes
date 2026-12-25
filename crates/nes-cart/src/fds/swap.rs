//! Automatic side changes: noticing that a game waits for another side, and
//! which one it wants.
//!
//! A game that asks for another side looks at `$4032` until the disk has been
//! out and one is back in, then has the BIOS compare the header with the side
//! it needs. That comparison names the side, but comes only after the change.
//! Before it there is nothing to go by: some games read `$4032` once per frame
//! while they wait, others do so all the time and just note that the disk has
//! been changed. Taking the disk out to see what happens would disturb the
//! second kind.
//!
//! So the board asks a question (`disk_question`) and the console finds the
//! answer: it changes the disk in a copy of itself, runs the copy beside the
//! game for a moment, with the same buttons pressed, and sees whether it goes
//! for the new disk, or no longer looks at the drive while the real one still
//! does. Only what the copy does after it has seen the empty drive counts: until
//! then it knows nothing that the game does not. A game that was not waiting
//! carries on, and nothing happens to the real one.

use super::{image, image::LEAD_IN, Fds, FRAME_CYCLES};

/// Reads of `$4032`, each within `CHECK_GAP` frames of the previous one, after
/// which it is worth asking whether the game waits for a side.
pub(super) const CHECKS_TO_ASK: u32 = 4;
const CHECK_GAP: u32 = 100;
/// Frames a question lasts. Most games go for the new disk within a second; the
/// slowest known (Nazoler Land, with a scene in between) take more than four.
pub(super) const ASK_FRAMES: u32 = 330;
/// Frames from the end of a question to the next.
pub(super) const PAUSE_FRAMES: u32 = 30;
/// Frames the drive is empty, in the copy and in the change that follows (as in
/// Mesen2, Core/NES/Mappers/FDS/Fds.cpp). Many games make sure that the disk is
/// really out: 19 looks every 31 frames, Kineko waits for 51.
pub(super) const EMPTY_FRAMES: u32 = 77;
/// Frames between the copy going for the disk and the answer. A game that was
/// about to read the disk anyway does it in this time without a change.
pub(super) const CONFIRM_FRAMES: u32 = 15;
/// Moonball Magic is content with the change and reads the disk much later. A
/// copy that has not looked at the drive for this many frames got what it was
/// waiting for...
pub(super) const QUIET_FRAMES: u32 = 75;
/// ...if the game looked within this time. (Both may have gone on to a part that
/// has no use for the drive.)
pub(super) const STILL_LOOKING_FRAMES: u32 = 60;

/// A game can miss a change and wait for another: Pulsar no Hikari looks again
/// one and a half seconds after the disk has gone whether it is still out. The
/// sign of it is this many reads since the disk came in, half a second of a
/// loop that does nothing else. (Halley Wars does just that before it believes
/// in the new disk, but counts with 16 bits.)
pub(super) const MISSED_CHECKS: u32 = 100_000;
/// Reads per frame, at least, in such a loop. A game that goes on and looks at
/// the drive now and then would get there too, half an hour later.
const BUSY_READS: u32 = 100;
/// Then the disk is out for longer.
pub(super) const LONG_EMPTY_FRAMES: u32 = 100;
pub(super) const MAX_ATTEMPTS: u32 = 10;
/// The frames of an automatic change that `pending` counts. The rest comes
/// before that and is in `next_question`, which has no other use at that time:
/// players up to v0.4.0 refuse states with more than 60 frames in `pending`.
const PENDING_FRAMES: u32 = 60;

/// Reads of `$4032` in this frame, and in all frames since the last one with
/// fewer than `BUSY_READS`.
#[derive(Clone, Copy, Default)]
pub(super) struct Reads {
    frame: u32,
    busy: u32,
}

/// The copy of a board whose disk is being changed to see what the game does.
#[derive(Clone, Copy)]
pub(super) struct Trial {
    /// The side that was in the drive.
    side: usize,
    /// The game has seen that the disk is out.
    saw_empty: bool,
    went: Option<Went>,
}

impl Trial {
    /// Going for the disk says more than having stopped to look.
    fn can_say_more(&self, for_the_disk: bool) -> bool {
        self.saw_empty && self.went.is_none_or(|went| for_the_disk && !went.for_the_disk)
    }

    #[cfg(test)]
    pub(super) fn went(&self) -> bool {
        self.went.is_some()
    }
}

/// What the copy did after that. Nothing else is to be learned then, unless it
/// had only stopped looking and looks again.
#[derive(Clone, Copy)]
struct Went {
    frame: u32,
    for_the_disk: bool,
}

impl Fds {
    /// Bytes 15-24 of a side's disk info block: maker, game name and type,
    /// revision, side, disk number, disk type and an unused byte.
    pub(super) fn header(&self, side: usize) -> &[u8] {
        let start = side * self.side_len + LEAD_IN + 1 + 15;
        &self.disk[start..start + 10]
    }

    /// Forget everything that would lead to a change. The next one has to wait
    /// until the head has reached the end of a side.
    pub(super) fn cancel_swap(&mut self) {
        self.searched = None;
        self.attempt = None;
        self.next_question = None;
        self.wanted = None;
        self.last_check = 0;
        self.checks = 0;
        self.reads = Reads::default();
    }

    /// Whether the disk, as it is now, has something to read on this side.
    fn readable(&self, side: usize) -> bool {
        image::label(&self.disk[side * self.side_len..][..self.side_len]).is_some()
    }

    /// The next side for which `fits` is true, or this one.
    fn next_side(&self, side: usize, fits: impl Fn(usize) -> bool) -> usize {
        (1..self.sides).map(|n| (side + n) % self.sides).find(|&side| fits(side)).unwrap_or(side)
    }

    /// The game reads the drive status.
    pub(super) fn poll_drive(&mut self) {
        if !self.auto_swap || self.sides < 2 {
            return;
        }
        self.reads.frame = self.reads.frame.saturating_add(1);
        self.reads.busy = self.reads.busy.saturating_add(1);
        if let Some(trial) = &mut self.trial {
            trial.saw_empty |= self.inserted.is_none();
            if trial.went.is_some_and(|went| !went.for_the_disk) {
                trial.went = None;
                self.wanted = None;
            }
        }
        self.checks = if self.frame.wrapping_sub(self.last_check) < CHECK_GAP {
            self.checks.saturating_add(1)
        } else {
            0
        };
        self.last_check = self.frame;
        let Some(side) = self.inserted.filter(|_| self.disk_at_rest()) else {
            return;
        };
        if let Some(attempt @ 1..MAX_ATTEMPTS) = self.attempt.filter(|_| self.reads.busy > MISSED_CHECKS) {
            self.change_disk(side, attempt + 1);
        } else if let Some(side) = self.wanted.filter(|_| self.trial.is_none()) {
            // If the game has not read the disk since the last change, it has
            // missed that one.
            let attempt = self.attempt.map_or(1, |last| last.saturating_add(1).min(MAX_ATTEMPTS));
            self.cancel_swap();
            self.change_disk(side, attempt);
            // Should the game still wait after that, it is asked again.
            self.searched = Some(0);
        }
    }

    fn change_disk(&mut self, side: usize, attempt: u32) {
        let frames = if attempt == 1 { EMPTY_FRAMES } else { LONG_EMPTY_FRAMES };
        self.attempt = Some(attempt);
        self.wanted = None;
        self.checks = 0;
        self.last_check = self.frame;
        self.inserted = None;
        self.goes_in_after(side, frames);
    }

    /// Whatever the game was waiting for is over, but not a change under way.
    pub(super) fn forget_the_game(&mut self) {
        let rest = self.pending.and(self.next_question);
        self.cancel_swap();
        self.next_question = rest;
    }

    /// The disk goes in when this many more frames (not 0) have begun.
    pub(super) fn goes_in_after(&mut self, side: usize, frames: u32) {
        (self.next_question, self.pending) = match frames.checked_sub(PENDING_FRAMES) {
            Some(more @ 1..) => (Some(more), Some((side, PENDING_FRAMES * FRAME_CYCLES))),
            _ => (None, Some((side, frames * FRAME_CYCLES - 1 - self.frame_clock))),
        };
    }

    /// The time in `pending` has begun.
    pub(super) fn pending_runs(&self) -> bool {
        self.next_question.is_none()
    }

    /// Aspic and Titanic Mystery read `$4032` in two places by turns while the
    /// drive is empty: the first goes back to waiting for the disk to go out if
    /// it finds one, the second goes on. So the disk goes in before a second
    /// one, counted from the read that found the drive empty, and at the next
    /// attempt before a first one. A game that does not look has no such places.
    pub(super) fn may_go_in(&self) -> bool {
        let looking = self.frame.wrapping_sub(self.last_check) < 2;
        let first = self.checks.wrapping_add(self.attempt.unwrap_or(0)) % 2 == 1;
        // (A full counter can't tell. No game gets there, a made-up state does.)
        self.attempt.is_none() || !looking || first || self.checks == u32::MAX
    }

    pub(super) fn count_frame(&mut self) {
        if self.reads.frame < BUSY_READS {
            self.reads.busy = 0;
        }
        self.reads.frame = 0;
        if self.pending.is_some() {
            self.next_question = self.next_question.and_then(|more| more.checked_sub(1)).filter(|&more| more > 0);
            return;
        }
        if !self.auto_swap || self.sides < 2 {
            return;
        }
        if self.trial.is_some() {
            if self.inserted.is_some() && self.frame.wrapping_sub(self.last_check) >= QUIET_FRAMES {
                self.takes_any_side(false);
            }
            return;
        }
        let polling = self.checks >= CHECKS_TO_ASK && self.frame.wrapping_sub(self.last_check) < CHECK_GAP;
        let given_up = self.attempt == Some(MAX_ATTEMPTS);
        if !polling || given_up || self.searched.is_none() || self.inserted.is_none() || !self.disk_at_rest() {
            self.next_question = None;
            self.wanted = None;
        } else if let Some(n @ 1..) = self.next_question {
            self.next_question = Some(n - 1);
        } else {
            // (An answer that is there already stays until the next look.)
            self.next_question = Some(ASK_FRAMES + PAUSE_FRAMES);
        }
    }

    /// For how many frames the board has been wondering whether the game
    /// waits for another side.
    pub(super) fn question_frames(&self) -> Option<u32> {
        if !self.auto_swap || self.sides < 2 || self.inserted.is_none() {
            return None;
        }
        let left = self.next_question?.checked_sub(PAUSE_FRAMES)?;
        self.wanted.is_none().then(|| ASK_FRAMES.saturating_sub(left))
    }

    /// Make this copy of the board the one whose disk is changed.
    pub(super) fn start_trial(&mut self) {
        let side = self.inserted.unwrap_or(0);
        self.cancel_swap();
        self.trial = Some(Trial { side, saw_empty: false, went: None });
        self.change_disk(self.next_side(side, |side| self.readable(side)), 1);
        // The next read is the one that finds the drive empty.
        self.checks = 1;
    }

    /// A disk goes in, automatically or by hand.
    pub(super) fn disk_goes_in(&mut self, side: usize) {
        self.inserted = Some(side);
        self.pending = None;
        self.by_hand = false;
        self.next_question = None;
        self.checks = 0;
        self.reads = Reads::default();
    }

    /// The head starts to read: the change has worked. In a trial that is the
    /// answer from a game that has not used the BIOS check.
    pub(super) fn disk_starts(&mut self) {
        self.attempt = None;
        self.takes_any_side(true);
    }

    /// In a trial: the change was what the game waited for, but it does not say
    /// which side it wants. So it gets the next one.
    fn takes_any_side(&mut self, for_the_disk: bool) {
        if let Some(trial @ Trial { side, .. }) = self.trial.filter(|trial| trial.can_say_more(for_the_disk)) {
            self.wanted = Some(self.next_side(side, |side| self.readable(side)));
            self.trial = Some(Trial { went: Some(Went { frame: self.frame, for_the_disk }), ..trial });
        }
    }

    /// The answer has come. It is about a game that still looks.
    pub(super) fn waits_for(&mut self, side: usize) {
        if self.frame.wrapping_sub(self.last_check) < STILL_LOOKING_FRAMES {
            self.wanted = Some(side);
        }
    }

    /// The answer, in the copy where it was found and on the board that asked.
    pub(super) fn side_wanted(&self) -> Option<usize> {
        let too_soon = |trial: &Trial| trial.went.is_some_and(|went| self.frame.wrapping_sub(went.frame) < CONFIRM_FRAMES);
        self.wanted.filter(|_| !self.trial.as_ref().is_some_and(too_soon))
    }

    /// The BIOS is about to compare the header with `request`.
    pub(super) fn check_header(&mut self, request: &[u8; 10]) {
        // The player has the disk in hand, or the head is over it: a transfer
        // must not go on in the middle of another side.
        if self.by_hand || self.drive.scanning {
            return;
        }
        let before = self.trial.map_or(self.inserted, |trial| Some(trial.side));
        let from = before.unwrap_or(0);
        let fits = |side: usize| {
            self.readable(side)
                && self.header(side).iter().zip(request).all(|(&have, &want)| want == 0xff || have == want)
        };
        // The side that is in will do if it fits, also when others do: the
        // sides of some unlicensed disks all have the same header, and the BIOS
        // starts any disk whose side and disk numbers are 0. Otherwise the
        // other side of the same disk comes first (two disks may use the same
        // numbers), then the sides after it.
        let others = std::iter::once(from ^ 1).chain((from..from + self.sides).map(|side| side % self.sides));
        let asked = if before.is_some_and(fits) {
            from
        } else if let Some(side) = others.filter(|&side| side < self.sides).find(|&side| fits(side)) {
            side
        } else {
            return;
        };
        let several_fit = (0..self.sides).filter(|&side| fits(side)).count() > 1;
        if let Some(trial) = self.trial {
            if !trial.can_say_more(true) {
                return;
            }
            if asked != trial.side {
                self.wanted = Some(asked);
            } else if several_fit {
                // It went for the new disk and would take several: then the one
                // it had was not the one it wanted.
                self.wanted = Some(self.next_side(trial.side, fits));
            }
            self.trial = Some(Trial { went: Some(Went { frame: self.frame, for_the_disk: true }), ..trial });
        } else if self.auto_swap {
            // Nothing more happens before the disk has been read to its end.
            self.cancel_swap();
            self.disk_goes_in(asked);
        }
    }
}
