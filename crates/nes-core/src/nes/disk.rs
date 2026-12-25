//! Famicom Disk System: finding out whether a game waits for another disk
//! side, for the board's automatic changes.
//!
//! Only the game knows, so the question goes to the game: the console copies
//! itself, changes the disk in the copy and runs it beside the game, a frame
//! for a frame. The player does the same to both, so whatever the copy does
//! otherwise comes from the disk. If it goes for the new one, or stops looking
//! at the drive, the game was waiting, and the board makes the change for real.
//! The real game notices nothing of a question whose answer is no.

use super::Nes;

impl Nes {
    /// To be called at the end of whatever runs the console, with the number of
    /// the frame it began in. The copy never gets ahead of the game: it might
    /// do what the game is about to do by itself, and that would look like an
    /// answer. Save states do not contain it, so after loading one the
    /// question starts again.
    pub(super) fn disk_question_after(&mut self, frame: u64) {
        if self.ppu.frame_count == frame {
            return;
        }
        let Some(age) = self.cart.disk_question() else {
            self.disk_trial = None;
            return;
        };
        let Some(copy) = &mut self.disk_trial else {
            if age > 0 {
                self.cart.restart_disk_question();
            }
            self.disk_trial = self.copy_with_disk_change().map(Box::new);
            return;
        };
        for port in 0..2 {
            copy.controllers[port].buttons = self.controllers[port].buttons;
            copy.peripherals[port].follow(&self.peripherals[port]);
        }
        copy.run_frame();
        if let Some(side) = copy.cart.disk_wanted() {
            self.cart.set_disk_wanted(side);
            self.disk_trial = None;
        }
    }

    fn copy_with_disk_change(&self) -> Option<Nes> {
        let mut copy = Nes::assemble(self.region, (self.mapper_id, self.submapper), self.rom_crc32, None, self.cart.copy_board()?);
        copy.load_state(&self.save_state()).ok()?;
        copy.famicom_paddle = self.famicom_paddle;
        copy.cart.start_disk_trial();
        Some(copy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controller::{InputDevice, Peripheral};

    const WAITS: u8 = 0;
    const ONLY_NOTES_CHANGES: u8 = 1;
    const WANTS_IT_OUT_FOR_LONG: u8 = 2;
    const TAKES_ITS_TIME: u8 = 3;
    const READS_LATER: u8 = 4;

    /// A BIOS of our own whose program reads side A to its end and then looks
    /// at the drive. The first kind does so once per frame, waits for the disk
    /// to go out and come back, asks for side B, reads that and is content
    /// (`$10`). The second counts the frames without a disk (`$11`), as do the
    /// others once they have what they wanted. The third looks all the time,
    /// and only believes that the disk is out if it still is 60 looks at
    /// `$2002` later (that is 90 frames, for it misses every third). The next
    /// is like the first, but goes for the disk 80 looks after it went out,
    /// and takes any side. The last does something else once the disk has been
    /// changed (`$10`), and neither reads it nor looks at the drive again.
    fn bios(kind: u8) -> Vec<u8> {
        let mut rom = vec![0xea; 0x2000];
        let mut put = |at: usize, code: &[u8]| rom[at..at + code.len()].copy_from_slice(code);
        // SEI; LDX #$FF; TXS; LDA #$83; STA $4023; JSR read_side
        put(0x000, &[0x78, 0xa2, 0xff, 0x9a, 0xa9, 0x83, 0x8d, 0x23, 0x40, 0x20, 0x80, 0xe0]);
        // LDA kind; CMP #1; BEQ notes; BCS others
        put(0x00c, &[0xad, 0x80, 0xe1, 0xc9, 0x01, 0xf0, 0x1d, 0xb0, 0x53]);
        // out: JSR look; BEQ out; in: JSR look; BNE in
        put(0x015, &[0x20, 0xa0, 0xe0, 0xf0, 0xfb, 0x20, 0xa0, 0xe0, 0xd0, 0xfb]);
        // go: $00 = $E190; JSR CheckDiskHeader; JSR read_side; INC $10
        put(0x01f, &[0xa9, 0x90, 0x85, 0x00, 0xa9, 0xe1, 0x85, 0x01]);
        put(0x027, &[0x20, 0x45, 0xe4, 0x20, 0x80, 0xe0, 0xe6, 0x10]);
        // notes: JSR look; BEQ notes; INC $11; JMP notes
        put(0x030, &[0x20, 0xa0, 0xe0, 0xf0, 0xfb, 0xe6, 0x11, 0x4c, 0x30, 0xe0]);
        // long: LDA $4032; AND #1; BEQ long; LDX #60; wait: BIT $2002; BPL wait; DEX; BNE wait
        put(0x040, &[0xad, 0x32, 0x40, 0x29, 0x01, 0xf0, 0xf9]);
        put(0x047, &[0xa2, 60, 0x2c, 0x02, 0x20, 0x10, 0xfb, 0xca, 0xd0, 0xf8]);
        // LDA $4032; AND #1; BEQ long; in: LDA $4032; AND #1; BNE in; JMP go
        put(0x051, &[0xad, 0x32, 0x40, 0x29, 0x01, 0xf0, 0xe8]);
        put(0x058, &[0xad, 0x32, 0x40, 0x29, 0x01, 0xd0, 0xf9, 0x4c, 0x1f, 0xe0]);
        // others: CMP #2; BEQ long; out: JSR look; BEQ out; JMP next
        put(0x068, &[0xc9, 0x02, 0xf0, 0xd4, 0x20, 0xa0, 0xe0, 0xf0, 0xfb, 0x4c, 0xb0, 0xe0]);
        // next: LDA kind; CMP #4; BEQ later; LDX #80; time: JSR look; DEX; BNE time; JMP any
        put(0x0b0, &[0xad, 0x80, 0xe1, 0xc9, 0x04, 0xf0, 0x0b, 0xa2, 80]);
        put(0x0b9, &[0x20, 0xa0, 0xe0, 0xca, 0xd0, 0xfa, 0x4c, 0x79, 0xe0]);
        // later: JSR look; BNE later; INC $10; stop: JMP stop
        put(0x0c2, &[0x20, 0xa0, 0xe0, 0xd0, 0xfb, 0xe6, 0x10, 0x4c, 0xc9, 0xe0]);
        // any: LDA #$A0; STA $00 and so on
        put(0x079, &[0xa9, 0xa0, 0x4c, 0x21, 0xe0]);
        // read_side: motor on, wait until ready, wait for the end, motor off
        put(0x080, &[0xa9, 0x2d, 0x8d, 0x25, 0x40, 0xad, 0x32, 0x40, 0x29, 0x02, 0xd0, 0xf9]);
        put(0x08c, &[0xad, 0x32, 0x40, 0x29, 0x02, 0xf0, 0xf9, 0xa9, 0x2e, 0x8d, 0x25, 0x40, 0x60]);
        // look: BIT $2002; BPL look; LDA $4032; AND #1; RTS
        put(0x0a0, &[0x2c, 0x02, 0x20, 0x10, 0xfb, 0xad, 0x32, 0x40, 0x29, 0x01, 0x60]);
        put(0x180, &[kind]);
        put(0x190, &[0x01, b'T', b'S', b'T', b' ', 0xff, 1, 0xff, 0xff, 0xff]);
        put(0x1a0, &[0x01, b'T', b'S', b'T', b' ', 0xff, 0xff, 0xff, 0xff, 0xff]);
        put(0x445, &[0x60]);
        put(0x1ffa, &[0x00, 0xe0, 0x00, 0xe0, 0x00, 0xe0]);
        rom
    }

    fn console(kind: u8) -> Nes {
        let mut disk = Vec::new();
        for side in 0..2 {
            let start = disk.len();
            disk.push(1);
            disk.extend_from_slice(b"*NINTENDO-HVC*");
            disk.extend_from_slice(&[0x01, b'T', b'S', b'T', b' ', 0, side, 0, 0, 0]);
            disk.resize(start + 65500, 0);
        }
        Nes::from_disk(&disk, &bios(kind)).unwrap()
    }

    fn run_until(nes: &mut Nes, done: impl Fn(&Nes) -> bool) {
        let start = nes.ppu.frame_count;
        while !done(nes) {
            assert!(nes.ppu.frame_count < start + 1400, "nothing happens");
            nes.run_frame();
        }
    }

    #[test]
    fn a_game_that_waits_gets_its_side_also_after_loading_a_state() {
        let mut nes = console(WAITS);
        let mut states = Vec::new();
        let mut asked = 0;
        while nes.disk_inserted() == Some(0) {
            assert!(nes.ppu.frame_count < 600, "nothing happens");
            let state = nes.save_state();
            nes.run_frame();
            if nes.disk_trial.is_some() && asked == 0 {
                asked = nes.ppu.frame_count;
            }
            // Now and then during the question, and when the answer is there
            // but the disk is still in.
            let due = nes.ppu.frame_count.is_multiple_of(19) || nes.disk_inserted() != Some(0);
            if nes.ppu.frame_count > 320 && due {
                states.push(state);
            }
        }
        let changed = nes.ppu.frame_count;
        assert!(states.len() > 4);
        assert_eq!((nes.disk_inserted(), nes.peek(0x10)), (Some(1), 0));
        for state in states {
            // The question starts again and takes as long as before, give or
            // take the frames in which the program does not look.
            let mut nes = console(WAITS);
            nes.load_state(&state).unwrap();
            assert!(nes.save_state() == state);
            let due = changed.max(nes.ppu.frame_count + 1 + changed - asked);
            run_until(&mut nes, |nes| nes.disk_inserted() != Some(0));
            assert!((due - 2..=due + 2).contains(&nes.ppu.frame_count), "{} instead of {due}", nes.ppu.frame_count);
        }
        // The game reads its side, and nobody takes that out again.
        for _ in 0..800 {
            nes.run_frame();
        }
        assert_eq!((nes.disk_inserted(), nes.peek(0x10), nes.peek(0x11)), (Some(1), 1, 0));
    }

    #[test]
    fn a_game_that_reads_the_disk_only_later_gets_its_change() {
        let mut nes = console(READS_LATER);
        run_until(&mut nes, |nes| nes.peek(0x10) != 0);
        assert_eq!(nes.disk_inserted(), Some(1));
        for _ in 0..400 {
            nes.run_frame();
            assert!(nes.disk_trial.is_none());
        }
        assert_eq!((nes.disk_inserted(), nes.peek(0x10)), (Some(1), 1));
    }

    #[test]
    fn a_state_does_not_make_the_copy_run_ahead_of_the_game() {
        let mut nes = console(TAKES_ITS_TIME);
        run_until(&mut nes, |nes| nes.disk_inserted() != Some(0));
        // It has its side now and will read it soon. A copy that is ahead goes
        // for the disk first, as if it still wanted another one.
        for frame in 0..600 {
            if frame % 37 == 36 {
                let state = nes.save_state();
                nes = console(TAKES_ITS_TIME);
                nes.load_state(&state).unwrap();
            }
            nes.run_frame();
            assert_eq!(nes.disk_inserted(), Some(1), "{frame} frames later");
        }
        assert_eq!((nes.peek(0x10), nes.peek(0x11)), (1, 0));
    }

    #[test]
    fn a_game_that_has_missed_the_change_gets_a_longer_one() {
        let mut nes = console(WANTS_IT_OUT_FOR_LONG);
        run_until(&mut nes, |nes| nes.peek(0x10) != 0);
        for _ in 0..300 {
            nes.run_frame();
        }
        assert_eq!((nes.disk_inserted(), nes.peek(0x10), nes.peek(0x11)), (Some(1), 1, 0));
    }

    #[test]
    fn a_game_that_only_notes_changes_never_sees_one() {
        let mut nes = console(ONLY_NOTES_CHANGES);
        let mut left_alone = console(ONLY_NOTES_CHANGES);
        left_alone.set_auto_disk(false);
        let mut questions = 0;
        for _ in 0..1000 {
            nes.run_frame();
            left_alone.run_frame();
            questions += u32::from(nes.disk_trial.is_some());
            assert_eq!((nes.cpu_state(), nes.disk_inserted()), (left_alone.cpu_state(), Some(0)));
        }
        assert!(questions > 200);
        // A copy made after loading a state gets as much time as any other.
        run_until(&mut nes, |nes| nes.cart.disk_question() == Some(100));
        let state = nes.save_state();
        nes.load_state(&state).unwrap();
        for age in [0, 1, 2] {
            nes.run_frame();
            assert!(nes.disk_trial.is_some());
            assert_eq!(nes.cart.disk_question(), Some(age));
        }
        assert_eq!(nes.peek(0x11), 0);
        assert!(nes.frame_buffer() == left_alone.frame_buffer());
    }

    #[test]
    fn a_change_by_hand_ends_the_question() {
        let mut nes = console(WAITS);
        run_until(&mut nes, |nes| nes.disk_trial.is_some());
        nes.insert_disk(Some(0));
        assert!(nes.disk_trial.is_none());
        // The game gets the disk back it was given, notices that this is the
        // wrong side and says which one it needs.
        for _ in 0..70 {
            nes.run_frame();
            assert!(nes.disk_trial.is_none());
        }
        assert_eq!(nes.disk_inserted(), Some(1));
    }

    #[test]
    fn releasing_a_button_in_the_copy_is_not_a_disk_request() {
        let mut n = console(ONLY_NOTES_CHANGES);
        run_until(&mut n, |n| n.disk_trial.is_some());

        // Drop the existing copy but preserve the completed search.
        n.set_auto_disk(true);
        n.set_buttons(0, 1);

        // LDA #1; STA $4016
        // loop: LDA $4016; AND #1; BNE held
        // JMP $E080                  ; read the current disk
        // held: LDA $4032; JMP loop
        let code = [
            0xa9, 1, 0x8d, 0x16, 0x40,
            0xad, 0x16, 0x40, 0x29, 1, 0xd0, 3,
            0x4c, 0x80, 0xe0,
            0xad, 0x32, 0x40, 0x4c, 5, 2,
        ];

        n.ram[0x200..0x200 + code.len()].copy_from_slice(&code);
        n.pc = 0x200;

        for _ in 0..110 {
            n.run_frame();
        }

        assert_eq!(n.disk_inserted(), Some(0));
    }

    #[test]
    fn batched_cycles_advance_the_disk_trial_each_frame() {
        let mut normal = console(WAITS);
        let mut batched = console(WAITS);

        run_until(&mut normal, |n| n.disk_trial.is_some());
        run_until(&mut batched, |n| n.disk_trial.is_some());

        for _ in 0..200 {
            normal.run_frame();
        }

        batched.run_cycles(200 * 29_780);

        assert_eq!(normal.disk_inserted(), Some(1));
        assert_eq!(batched.disk_inserted(), normal.disk_inserted());
    }

    #[test]
    fn the_copy_gets_what_the_player_does_meanwhile() {
        for device in [InputDevice::Joypad, InputDevice::Zapper, InputDevice::Vaus] {
            let mut nes = console(ONLY_NOTES_CHANGES);
            nes.set_device(1, device);
            run_until(&mut nes, |nes| nes.disk_trial.is_some());
            nes.run_frame();
            for held in [true, false, true] {
                nes.set_buttons(0, if held { 0x81 } else { 0 });
                nes.set_buttons(1, u8::from(held));
                nes.set_zapper(1, held.then_some((12, 34)), held);
                nes.set_vaus(1, if held { 200 } else { 100 }, held);
                nes.run_frame();
                let copy = nes.disk_trial.as_ref().unwrap();
                assert_eq!([0, 1].map(|port| copy.controllers[port].buttons), [0, 1].map(|port| nes.controllers[port].buttons));
                let done = |nes: &Nes| match nes.peripherals[1] {
                    Peripheral::Zapper { aim, trigger } => (aim, trigger, 0),
                    Peripheral::Vaus { position, fire, .. } => (None, fire, position),
                    _ => (None, false, 0),
                };
                assert_eq!(done(copy), done(&nes));
                assert_eq!(done(copy).1, held && device != InputDevice::Joypad);
            }
            // With another device the question starts again, in a copy that has it.
            let other = if device == InputDevice::Zapper { InputDevice::Vaus } else { InputDevice::Zapper };
            nes.set_device(1, other);
            assert!(nes.disk_trial.is_none());
            nes.run_frame();
            let copy = nes.disk_trial.as_ref().unwrap();
            assert_eq!(copy.device(1), other);
            assert_eq!(copy.cart.disk_inserted(), Some(1), "it has only just gone out");
        }
    }
}
