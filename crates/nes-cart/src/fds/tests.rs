use super::drive::REWIND_CYCLES;
use super::image::{disk_sides, surface, BLOCK_GAP, LEAD_IN, SIDE_BYTES};
use super::swap::{
    ASK_FRAMES, CHECKS_TO_ASK, CONFIRM_FRAMES, EMPTY_FRAMES, LONG_EMPTY_FRAMES, MAX_ATTEMPTS, MISSED_CHECKS, PAUSE_FRAMES,
    QUIET_FRAMES, STILL_LOOKING_FRAMES,
};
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

pub(super) fn drive() -> Fds {
    let disk = image();
    let (info, _) = load(&disk, &[0; 0x2000]).unwrap();
    let mut fds = Fds::new(&info, &disk_sides(&disk).unwrap().0).unwrap();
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
    let (sides, problem) = disk_sides(&disk).unwrap();
    assert_eq!((sides.len(), problem), (2, None));
    assert!(is_disk_image(&image()) && is_disk_image(&image()[16..]) && !is_disk_image(b"NES\x1a"));
    let surface = surface(sides[0]).unwrap();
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

fn frames(fds: &mut Fds, n: u32) {
    for _ in 0..n * FRAME_CYCLES {
        fds.cpu_clock();
    }
}

/// Read side A to its end, as the BIOS does looking for a file that is not there.
fn search_in_vain(fds: &mut Fds) {
    read_bytes(fds, 1);
    while fds.drive.motor {
        fds.cpu_clock();
    }
}

/// Look at the drive once per frame until the disk is out.
fn frames_until_ejected(fds: &mut Fds, most: u32) -> Option<u32> {
    (0..most).find(|_| {
        frames(fds, 1);
        fds.cpu_read(0x4032, 0) & 1 != 0
    })
}

#[test]
fn after_a_fruitless_search_a_waiting_game_gets_the_side_it_waits_for() {
    let mut fds = drive();
    // A game checking the drive every frame during play keeps its disk.
    for _ in 0..200 {
        frames(&mut fds, 1);
        assert_eq!(fds.cpu_read(0x4032, 0) & 1, 0);
    }
    // The BIOS searches the whole side: the head reaches its end.
    search_in_vain(&mut fds);
    // The board has to be told that the game waits. Until then the disk
    // stays, however long the game looks.
    assert_eq!(fds.disk_question(), None);
    assert_eq!(frames_until_ejected(&mut fds, 10), None);
    assert!(fds.disk_question().is_some());
    fds.set_disk_wanted(1);
    assert_eq!(fds.disk_question(), None);
    // The next check ejects the disk...
    assert_eq!(frames_until_ejected(&mut fds, 1), Some(0));
    // ...and 77 frames later the side the game waits for is in.
    assert_eq!(fds.inserted, None);
    // (A game that looks may have to look once or twice more for that.)
    frames(&mut fds, EMPTY_FRAMES - 1);
    assert_eq!(fds.cpu_read(0x4032, 0) & 1, 1);
    frames(&mut fds, 2);
    assert_eq!(fds.cpu_read(0x4032, 0) & 1, 0);
    assert_eq!(fds.disk_inserted(), Some(1));
    // A game that has missed the change goes on waiting and is asked again.
    assert_eq!(frames_until_ejected(&mut fds, 10), None);
    assert!(fds.disk_question().is_some());
    // The side stays in without another answer. Once the game reads it there
    // is no question any more.
    assert_eq!(frames_until_ejected(&mut fds, 500), None);
    read_bytes(&mut fds, 20);
    frames(&mut fds, 1);
    assert_eq!(fds.disk_question(), None);
}

#[test]
fn a_game_that_misses_the_change_gets_another_one_a_few_times() {
    let mut fds = drive();
    let look_all_the_time = |fds: &mut Fds, frames: u32| {
        (0..frames * 1000).find(|_| {
            (0..30).for_each(|_| fds.cpu_clock());
            fds.cpu_read(0x4032, 0) & 1 != 0
        })
    };
    search_in_vain(&mut fds);
    look_all_the_time(&mut fds, 10);
    fds.set_disk_wanted(1);
    assert!(look_all_the_time(&mut fds, 10).is_some());
    for attempt in 2..=MAX_ATTEMPTS {
        while fds.cpu_read(0x4032, 0) & 1 != 0 {
            fds.cpu_clock();
        }
        assert_eq!(fds.disk_inserted(), Some(1));
        let looks = look_all_the_time(&mut fds, 200).unwrap();
        assert!((MISSED_CHECKS - 2..MISSED_CHECKS + 2).contains(&looks), "attempt {attempt}: {looks}");
        // This time it stays out for longer.
        frames(&mut fds, LONG_EMPTY_FRAMES - 1);
        assert_eq!(fds.cpu_read(0x4032, 0) & 1, 1);
    }
    // That is enough: the side stays in, and there are no more questions.
    frames(&mut fds, 3);
    assert_eq!(look_all_the_time(&mut fds, 200), None);
    assert_eq!((fds.disk_inserted(), fds.disk_question()), (Some(1), None));

    // A game may make sure with a 16-bit count that the disk is in.
    let mut fds = drive();
    search_in_vain(&mut fds);
    look_all_the_time(&mut fds, 10);
    fds.set_disk_wanted(1);
    look_all_the_time(&mut fds, 10);
    frames(&mut fds, EMPTY_FRAMES + 1);
    for _ in 0..=0xffff {
        fds.cpu_clock();
        assert_eq!(fds.cpu_read(0x4032, 0) & 1, 0);
    }

    // A game that reads the disk has not missed it, however often it looks.
    let mut fds = drive();
    search_in_vain(&mut fds);
    look_all_the_time(&mut fds, 10);
    fds.set_disk_wanted(1);
    look_all_the_time(&mut fds, 10);
    frames(&mut fds, EMPTY_FRAMES + 1);
    read_bytes(&mut fds, 20);
    assert_eq!(look_all_the_time(&mut fds, 300), None);
}

#[test]
fn the_drive_is_empty_long_enough_for_games_that_look_rarely_or_make_sure() {
    for copy in [false, true] {
        let mut fds = drive();
        search_in_vain(&mut fds);
        assert_eq!(frames_until_ejected(&mut fds, 10), None);
        if copy {
            fds.start_disk_trial();
        } else {
            fds.set_disk_wanted(1);
        }
        // 19 (Neunzehn) and Fairytale look every 31 frames and want to find the
        // drive empty three times. Kineko looks in 51 frames running.
        for look in 0..3 {
            assert_eq!(fds.cpu_read(0x4032, 0) & 1, 1, "look {look}, copy: {copy}");
            frames(&mut fds, 31);
        }
        assert_eq!(fds.cpu_read(0x4032, 0) & 1, 0, "copy: {copy}");
    }
}

#[test]
fn a_loop_that_notices_the_disk_with_every_other_read_does_not_miss_it() {
    // Reads this many cycles apart: to the second, and back to the first.
    for (there, back) in [(8, 9), (8, 11), (9, 10), (10, 9), (12, 14), (30, 7), (7, 30), (16, 16)] {
        for copy in [false, true] {
            let mut fds = drive();
            search_in_vain(&mut fds);
            assert_eq!(frames_until_ejected(&mut fds, 10), None);
            if copy {
                fds.start_disk_trial();
            } else {
                fds.set_disk_wanted(1);
            }
            let mut look = |cycles: u32| {
                (0..cycles).for_each(|_| fds.cpu_clock());
                fds.cpu_read(0x4032, 0) & 1 != 0
            };
            assert!(look(back), "out");
            while look(there) {
                // A disk seen here first: the game waits for it to go out again.
                assert!(look(back), "missed with {there} and {back} cycles, copy: {copy}");
            }
            assert_eq!((fds.disk_inserted(), fds.attempt), (Some(1), Some(1)));
        }
    }
}

#[test]
fn a_few_checks_far_apart_are_no_reason_to_ask() {
    let mut fds = drive();
    search_in_vain(&mut fds);
    frames(&mut fds, 200);
    for _ in 0..10 {
        frames(&mut fds, 120);
        fds.cpu_read(0x4032, 0);
        assert_eq!(fds.disk_question(), None);
    }
    for check in 0..CHECKS_TO_ASK {
        assert_eq!(fds.disk_question(), None, "check {check}");
        fds.cpu_read(0x4032, 0);
        frames(&mut fds, 1);
    }
    assert!(fds.disk_question().is_some());
}

#[test]
fn a_game_that_always_looks_at_the_drive_keeps_its_disk() {
    let mut fds = drive();
    search_in_vain(&mut fds);
    let (mut asked, mut asking) = (0, false);
    for _ in 0..3 * (ASK_FRAMES + PAUSE_FRAMES) {
        frames(&mut fds, 1);
        assert_eq!(fds.cpu_read(0x4032, 0) & 1, 0);
        // A question starts at 0 frames, counts them, and ends.
        if let Some(age) = fds.disk_question() {
            assert!(age <= ASK_FRAMES);
            asked += u32::from(!asking);
        }
        asking = fds.disk_question().is_some();
    }
    assert_eq!(asked, 3);
    // No question while the drive is reading, for a disk with one side, or
    // with automatic changes off.
    fds.cpu_write(0x4025, 0x2d);
    frames(&mut fds, 1);
    assert_eq!(fds.disk_question(), None);
    for (sides, auto) in [(1, true), (2, false)] {
        let mut fds = drive();
        fds.sides = sides;
        fds.set_auto_disk(auto);
        search_in_vain(&mut fds);
        for _ in 0..300 {
            frames(&mut fds, 1);
            assert_eq!(fds.cpu_read(0x4032, 0) & 1, 0);
            assert_eq!(fds.disk_question(), None);
        }
    }
}

#[test]
fn the_answer_is_what_the_game_does_after_a_change_in_the_copy() {
    let check = |side| [0x01, b'T', b'S', b'T', b' ', 0xff, side, 0xff, 0xff, 0xff];
    let copy = || {
        let mut fds = drive();
        search_in_vain(&mut fds);
        fds.start_disk_trial();
        assert_eq!(fds.cpu_read(0x4032, 0) & 1, 1, "out");
        frames(&mut fds, EMPTY_FRAMES - 1);
        assert_eq!(fds.cpu_read(0x4032, 0) & 1, 1, "still out");
        frames(&mut fds, 2);
        assert_eq!(fds.cpu_read(0x4032, 0) & 1, 0, "in again");
        assert_eq!(fds.disk_wanted(), None);
        // The copy asks no questions of its own.
        for _ in 0..200 {
            frames(&mut fds, 1);
            fds.cpu_read(0x4032, 0);
            assert_eq!(fds.disk_question(), None);
        }
        fds
    };
    // The game has the BIOS look for side B.
    let mut fds = copy();
    fds.bios_hook(&check(1));
    // The answer comes a little later, when it is clear that the game does not
    // do the same with the disk it had.
    assert_eq!(fds.disk_wanted(), None);
    frames(&mut fds, CONFIRM_FRAMES);
    assert_eq!(fds.disk_wanted(), Some(1));
    // It looks for the side it had, for whatever reason: it was not waiting
    // for another. That it then reads the disk changes nothing.
    let mut fds = copy();
    fds.bios_hook(&check(0));
    read_bytes(&mut fds, 20);
    assert!(fds.drive.scanning);
    frames(&mut fds, CONFIRM_FRAMES);
    assert_eq!(fds.disk_wanted(), None);
    // It takes any side, and will look at the files.
    let mut fds = copy();
    fds.bios_hook(&check(0xff));
    frames(&mut fds, CONFIRM_FRAMES);
    assert_eq!(fds.disk_wanted(), Some(1));
    // It reads the disk without the BIOS.
    let mut fds = copy();
    read_bytes(&mut fds, 20);
    frames(&mut fds, CONFIRM_FRAMES);
    assert_eq!(fds.disk_wanted(), Some(1));
}

#[test]
fn a_game_that_goes_for_the_disk_by_itself_ends_the_question() {
    let mut fds = drive();
    search_in_vain(&mut fds);
    assert_eq!(frames_until_ejected(&mut fds, 10), None);
    fds.set_disk_wanted(1);
    // The BIOS lets the motor stand for half a second after its header check.
    // A game that looks at the drive in its NMI must not lose the disk then.
    fds.bios_hook(&[0x01, b'T', b'S', b'T', b' ', 0xff, 1, 0xff, 0xff, 0xff]);
    assert_eq!((fds.disk_inserted(), fds.disk_question()), (Some(1), None));
    assert_eq!(frames_until_ejected(&mut fds, 200), None);
    assert_eq!((fds.disk_inserted(), fds.disk_question()), (Some(1), None));
}

#[test]
fn a_copy_that_looks_no_more_answers_only_for_a_game_that_still_looks() {
    let mut copy = drive();
    search_in_vain(&mut copy);
    copy.start_disk_trial();
    assert_eq!(frames_until_ejected(&mut copy, 1), Some(0));
    frames(&mut copy, QUIET_FRAMES - 1);
    assert_eq!(copy.disk_wanted(), None);
    frames(&mut copy, EMPTY_FRAMES + 2 - QUIET_FRAMES + CONFIRM_FRAMES);
    assert_eq!(copy.disk_wanted(), Some(1));
    // The game it was made from may have stopped looking as well.
    for (since, wanted) in [(1, Some(1)), (STILL_LOOKING_FRAMES - 1, Some(1)), (STILL_LOOKING_FRAMES, None)] {
        let mut fds = drive();
        search_in_vain(&mut fds);
        fds.cpu_read(0x4032, 0);
        frames(&mut fds, since);
        fds.set_disk_wanted(1);
        assert_eq!(fds.disk_wanted(), wanted, "{since} frames");
    }
}

/// Two disks whose sides use the same side and disk numbers.
fn two_disks() -> Fds {
    let one = image();
    let mut both = one.clone();
    both.extend_from_slice(&one[16..]);
    for side in 2..4 {
        both[16 + side * SIDE_BYTES + 18] = b'2';
    }
    let (info, _) = load(&both, &[0; 0x2000]).unwrap();
    let mut fds = Fds::new(&info, &disk_sides(&both).unwrap().0).unwrap();
    fds.cpu_write(0x4023, 0x83);
    fds
}

#[test]
fn a_header_check_that_fits_several_sides_does_not_end_automatic_changes() {
    let boot = [0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0, 0, 0xff, 0xff];
    let mut fds = two_disks();
    assert_eq!(fds.header(2)[..4], [0x01, b'T', b'S', b'2']);
    // The BIOS starts any disk that has side A in: both disks would do.
    fds.bios_hook(&boot);
    assert_eq!(fds.disk_inserted(), Some(0));
    fds.bios_hook(&[0x01, b'T', b'S', b'2', b' ', 0, 1, 0, 0, 0]);
    assert_eq!(fds.disk_inserted(), Some(3));
    // "Side A" of any disk: turn this one over and leave the other alone.
    fds.bios_hook(&boot);
    assert_eq!(fds.disk_inserted(), Some(2));
    // A side that is not on the disks: leave it to the game to say so.
    fds.bios_hook(&[0x01, b'X', b'Y', b'Z', b' ', 0, 1, 0, 0, 0]);
    assert_eq!(fds.disk_inserted(), Some(2));
    search_in_vain(&mut fds);
    frames_until_ejected(&mut fds, 10);
    assert!(fds.disk_question().is_some());
}

#[test]
fn states_of_older_versions_go_on_with_automatic_changes() {
    // Given up for good after a header check that fitted several sides.
    let mut fds = drive();
    search_in_vain(&mut fds);
    fds.auto_disabled = true;
    let saved = fds.save_state();
    fds.load_state(&saved).unwrap();
    assert!(!fds.auto_disabled);
    frames_until_ejected(&mut fds, 10);
    assert!(fds.disk_question().is_some());
    // Taken out automatically, side A due in 5 frames.
    let mut fds = drive();
    fds.inserted = None;
    fds.attempt = Some(5);
    let saved = fds.save_state();
    fds.load_state(&saved).unwrap();
    assert_eq!(fds.disk_inserted(), Some(0));
    frames(&mut fds, 4);
    assert_eq!(fds.cpu_read(0x4032, 0) & 1, 1);
    frames(&mut fds, 2);
    assert_eq!(fds.cpu_read(0x4032, 0) & 1, 0);
}

#[test]
fn restarting_on_the_last_transfer_rewinds_before_reading() {
    let mut fds = drive();
    fds.inserted = Some(1);
    fds.drive.position = fds.side_len - 1;
    fds.drive.end_of_head = false;
    fds.cpu_write(0x4025, 0x45);
    fds.cpu_clock();
    fds.cpu_write(0x4025, 0x45);
    assert!(fds.drive.end_of_head);
    fds.cpu_clock();
    assert_eq!(fds.drive.position, 0);
    assert_eq!(fds.drive.delay, REWIND_CYCLES);
}

#[test]
fn manual_swap_cancels_automatic_changes_and_polling_history() {
    let mut fds = drive();
    fds.searched = Some(0);
    fds.checks = 20;
    fds.last_check = 1;
    fds.frame = 1;
    fds.wanted = Some(0);
    fds.insert_disk(Some(1));
    assert_eq!((fds.checks, fds.last_check), (0, 0));
    for _ in 0..30 {
        fds.cpu_read(0x4032, 0);
    }
    assert_eq!(fds.disk_inserted(), Some(1));
    fds.next_question = Some(1);
    fds.insert_disk(None);
    fds.count_frame();
    assert_eq!(fds.disk_inserted(), None);
    assert_eq!((fds.searched, fds.next_question, fds.wanted), (None, None, None));
    // The side put in by hand stays while the game goes on looking.
    fds.insert_disk(Some(1));
    frames(&mut fds, 70);
    assert_eq!(frames_until_ejected(&mut fds, 700), None);
    assert_eq!((fds.disk_inserted(), fds.disk_question()), (Some(1), None));
}

#[test]
fn disk_images_accept_at_most_sixteen_sides() {
    let disk = image();
    let side = &disk[16..16 + SIDE_BYTES];
    assert!(load(&side.repeat(16), &[0; 8192]).is_ok());
    assert!(load(&side.repeat(17), &[0; 8192]).is_err());
}

#[test]
fn runaway_block_expansion_is_rejected() {
    let mut malformed = image()[16..16 + SIDE_BYTES].to_vec();
    malformed[56..].fill(4);
    assert!(load(&malformed, &[0; 8192]).is_err());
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
    assert_eq!(other.load_battery_ram(&after), BatteryFit::Exact);
    assert_eq!(other.battery_ram().unwrap(), &after[..]);
    assert_eq!(other.load_battery_ram(&before[..100]), BatteryFit::Refused);
    assert_eq!(other.battery_ram().unwrap(), &after[..]);
}

#[test]
fn restore_checks_disk_geometry_and_both_side_numbers() {
    use crate::mapper::rejects;
    let mut fds = drive();
    rejects(&mut fds, |s| s.disk.clear());
    rejects(&mut fds, |s| s.side_len = usize::MAX);
    rejects(&mut fds, |s| s.sides = usize::MAX);
    rejects(&mut fds, |s| s.inserted = Some(s.sides));
    rejects(&mut fds, |s| {
        s.inserted = None;
        s.pending = Some((s.sides, 0));
    });
    rejects(&mut fds, |s| s.drive.position = s.side_len + 1);
    rejects(&mut fds, |s| s.drive.delay = u32::MAX);
    rejects(&mut fds, |s| s.frame_clock = u32::MAX);
}

#[test]
fn legacy_state_at_the_end_of_the_last_side_rewinds() {
    let mut fds = drive();
    fds.inserted = Some(1);
    fds.drive.position = fds.side_len;
    fds.drive.end_of_head = false;
    fds.drive.scanning = true;
    let saved = fds.save_state();
    fds.load_state(&saved).unwrap();
    fds.cpu_write(0x4025, 0x45);
    fds.cpu_clock();
    assert_eq!(fds.drive.position, 0);
}

#[test]
fn polling_survives_a_wrapped_frame_number_and_full_poll_counter() {
    let mut fds = drive();
    fds.last_check = u32::MAX;
    fds.frame = 0;
    fds.checks = u32::MAX;
    fds.cpu_read(0x4032, 0);
    assert_eq!(fds.checks, u32::MAX);
    assert_eq!(fds.last_check, 0);
}

/// An image with a header for `count` sides, or without one, and these sides.
fn image_of(count: Option<u8>, sides: &[&[u8]]) -> Vec<u8> {
    let mut out = Vec::new();
    if let Some(count) = count {
        out.extend_from_slice(b"FDS\x1a");
        out.push(count);
        out.resize(16, 0);
    }
    out.extend(sides.concat());
    out
}

/// A side of the game with this name, as in the review of v0.5.0.
fn side_of(name: &[u8; 3]) -> Vec<u8> {
    let mut side = b"\x01*NINTENDO-HVC*\0".to_vec();
    side.extend_from_slice(name);
    side.resize(SIDE_BYTES, 0);
    side[56] = 2;
    side
}

fn open(image: &[u8]) -> (crate::RomInfo, Box<dyn Mapper>) {
    load(image, &[0; 0x2000]).unwrap()
}

#[test]
fn a_side_that_cannot_be_read_is_reported_and_the_others_keep_their_places() {
    let sides = [b"AAA", b"BBB", b"CCC", b"DDD"].map(side_of);
    let [a, b, c, d] = sides.each_ref().map(Vec::as_slice);
    let (empty, junk) = (vec![0; SIDE_BYTES], [0x55, 0xaa].repeat(SIDE_BYTES / 2));
    let named = |image: &[u8]| -> (Vec<Option<u8>>, Option<String>) {
        let (sides, problem) = disk_sides(image).unwrap();
        (sides.iter().map(|side| side.get(16).copied()).collect(), problem)
    };
    for count in [Some(4), Some(0), None] {
        let (found, problem) = named(&image_of(count, &[a, b, c, d]));
        assert_eq!((found, problem), (vec![Some(b'A'), Some(b'B'), Some(b'C'), Some(b'D')], None));
        for bad in [&empty[..], &junk[..]] {
            let image = image_of(count, &[a, b, bad, d]);
            let (found, problem) = named(&image);
            assert_eq!(found, [Some(b'A'), Some(b'B'), None, Some(b'D')]);
            assert!(problem.unwrap().starts_with("This disk image is damaged or incomplete: of its 4 sides, side 3 can't be read."));
            let (info, board) = open(&image);
            assert_eq!((board.disk_sides(), info.warnings.len(), info.damage.is_some()), (4, 1, true));
        }
    }
    // The file ends early, or in something that is no side.
    for (image, sides, bad) in [
        (image_of(Some(2), &[a]), 1, "of its 2 sides, side 2 "),
        (image_of(Some(4), &[a, b]), 2, "of its 4 sides, side 3, 4 "),
        (image_of(Some(3), &[a, b, &junk]), 2, "of its 3 sides, side 3 "),
        (image_of(None, &[a, &junk[..500]]), 1, "of its 2 sides, side 2 "),
        (image_of(Some(3), &[a, &junk, &empty]), 1, "of its 3 sides, side 2 "),
    ] {
        let (found, problem) = named(&image);
        assert_eq!(found.len(), sides);
        assert!(problem.as_ref().unwrap().contains(bad), "{problem:?}");
    }
    // Nothing is missing from a second side that nobody has written to, nor
    // from a short last one.
    for image in [
        image_of(Some(2), &[a, &empty]), image_of(None, &[a, &empty]), image_of(Some(1), &[a, &empty]),
        image_of(Some(2), &[a, &b[..3000]]), image_of(Some(1), &[a, b]), image_of(None, &[a, &[0; 72]]),
    ] {
        assert_eq!(named(&image).1, None);
    }
    for hopeless in [image_of(Some(2), &[&empty, b]), image_of(Some(1), &[]), b"FDS\x1a".to_vec()] {
        assert!(disk_sides(&hopeless).is_err());
    }
}

#[test]
fn a_damaged_image_still_takes_what_older_versions_saved_of_it() {
    let [a, b, d] = [b"AAA", b"BBB", b"DDD"].map(side_of);
    let empty = vec![0; SIDE_BYTES];
    // They stopped at the hole, as if the image had ended there.
    let (_, mut old) = open(&image_of(None, &[&a, &b]));
    let mut progress = old.battery_ram().unwrap().to_vec();
    progress[LEAD_IN + 500] = 0x77;
    assert_eq!(old.load_battery_ram(&progress), BatteryFit::Exact);
    let state = old.save_state();

    let image = image_of(Some(4), &[&a, &b, &empty, &d]);
    let (_, mut new) = open(&image);
    let whole = new.battery_ram().unwrap().to_vec();
    let expected = [&progress[..], &whole[progress.len()..]].concat();
    assert_eq!(new.load_battery_ram(&progress), BatteryFit::Partial);
    assert!(new.battery_ram().unwrap() == expected);
    assert_eq!(new.load_battery_ram(&progress[1..]), BatteryFit::Refused);

    let (_, mut new) = open(&image);
    new.load_state(&state).unwrap();
    assert!(new.battery_ram().unwrap() == expected);
    assert_eq!(new.disk_sides(), 4);
    assert!(!new.is_battery_of_another_game(&expected));
    // From here on its own states and saves have all four.
    let state = new.save_state();
    new.load_state(&state).unwrap();
    assert_eq!(new.load_battery_ram(&expected), BatteryFit::Exact);
    // The other way round the state has a side too many.
    assert!(old.load_state(&state).is_err());
}

#[test]
fn a_long_side_behind_the_hole_does_not_shut_out_what_older_versions_saved() {
    let [a, b] = [b"AAA", b"BBB"].map(side_of);
    // An ordinary full side: with 64 files it takes more than most.
    let mut d = side_of(b"DDD");
    d.truncate(56);
    d.extend_from_slice(&[2, 64]);
    for n in 0..64u8 {
        d.extend_from_slice(&[3, n, n]);
        d.extend_from_slice(b"FILE0000\x00\x60\xe8\x03\x00\x04");
        d.resize(d.len() + 1000, n);
    }
    d.resize(SIDE_BYTES, 0);
    let (_, mut old) = open(&image_of(None, &[&a, &b]));
    let side_len = old.battery_ram().unwrap().len() / 2;
    let mut progress = old.battery_ram().unwrap().to_vec();
    progress[side_len + LEAD_IN + 500] = 0x77;
    assert_eq!(old.load_battery_ram(&progress), BatteryFit::Exact);
    let state = old.save_state();
    let image = image_of(Some(4), &[&a, &b, &[0; SIDE_BYTES], &d]);
    let (_, mut new) = open(&image);
    let whole = new.battery_ram().unwrap().to_vec();
    let wide = whole.len() / 4;
    assert!(wide > side_len);
    let check = |new: &dyn Mapper| {
        let now = new.battery_ram().unwrap();
        for side in 0..2 {
            assert!(now[side * wide..][..side_len] == progress[side * side_len..][..side_len]);
            assert!(now[side * wide + side_len..][..wide - side_len].iter().all(|&byte| byte == 0));
        }
        assert!(now[2 * wide..] == whole[2 * wide..]);
    };
    assert_eq!(new.load_battery_ram(&progress), BatteryFit::Partial);
    check(&*new);
    let (_, mut new) = open(&image);
    new.load_state(&state).unwrap();
    check(&*new);
}

#[test]
fn a_side_that_cannot_be_read_is_not_the_one_a_game_asks_for() {
    let side = |side: u8, disk: u8| {
        let mut out = b"\x01*NINTENDO-HVC*\x01TST \x00".to_vec();
        out.extend([side, disk, 0, 0]);
        out.resize(SIDE_BYTES, 0);
        out
    };
    let image = image_of(Some(4), &[&side(0, 0), &side(1, 0), &[0; SIDE_BYTES], &side(1, 1)]);
    let (info, _) = open(&image);
    let mut fds = Fds::new(&info, &disk_sides(&image).unwrap().0).unwrap();
    // Side A of disk 1, whatever the game. The empty one has all zeros there, too.
    let request = [0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0, 0, 0xff, 0xff];
    fds.inserted = Some(3);
    fds.bios_hook(&request);
    assert_eq!(fds.inserted, Some(0));
    // With side B in, the copy of the board that tries a change gets side D.
    fds.inserted = Some(1);
    fds.start_disk_trial();
    assert_eq!(fds.pending.map(|(side, _)| side), Some(3));
    let state = fds.save_state();
    fds.load_state(&state).unwrap();
    fds.pending = None;
    fds.inserted = Some(3);
    fds.start_disk_trial();
    assert_eq!(fds.pending.map(|(side, _)| side), Some(0));
}

#[test]
fn a_disk_of_another_game_is_known_by_its_label_and_one_that_was_played_is_not() {
    let [a, b] = [b"AAA", b"BBB"].map(side_of);
    let disk = |sides: &[&[u8]]| open(&image_of(Some(sides.len() as u8), sides)).1;
    let bytes = |sides: &[&[u8]]| disk(sides).battery_ram().unwrap().to_vec();
    let mut game = disk(&[&a]);
    assert_eq!(game.battery_ram().unwrap().len(), bytes(&[&b]).len(), "nothing to see from the size");
    assert!(game.is_battery_of_another_game(&bytes(&[&b])));
    assert!(game.is_battery_of_another_game(&vec![0; bytes(&[&a]).len()]), "no disk at all");
    // Saving changes everything but the label.
    let mut played = bytes(&[&a]);
    played[LEAD_IN + 57..].fill(0x5a);
    assert!(!game.is_battery_of_another_game(&played));
    // What counts is the game's file, also when its disk has been written over.
    let other = bytes(&[&b]);
    assert_eq!(game.load_battery_ram(&other), BatteryFit::Exact);
    assert!(!game.is_battery_of_another_game(&played));
    assert!(game.is_battery_of_another_game(&other));
    let state = game.save_state();
    game.load_state(&state).unwrap();
    assert!(!game.is_battery_of_another_game(&played) && game.is_battery_of_another_game(&other));
    // A copying program that has filled its second side.
    assert!(!disk(&[&a, &a]).is_battery_of_another_game(&bytes(&[&a, &b])));
    assert!(disk(&[&a, &a]).is_battery_of_another_game(&bytes(&[&b, &b])));
    // Another size is refused as such.
    assert!(!game.is_battery_of_another_game(&bytes(&[&b, &b])) && !game.is_battery_of_another_game(&[]));
}

#[test]
fn an_image_knows_its_checksum_with_and_without_the_header() {
    let side = side_of(&[0; 3]);
    let (raw, whole) = (image_of(None, &[&side]), image_of(Some(1), &[&side]));
    let sums = |image: &[u8]| { let (info, _) = open(image); (info.crc32, info.twin_crc32) };
    assert_eq!(sums(&raw), (0x5892_f5c8, Some(0xafa5_3997)));
    assert_eq!(sums(&whole), (0xafa5_3997, Some(0x5892_f5c8)));
    let two = |count| image_of(count, &[&side, &side[..700]]);
    let ((raw, twin), (whole, back)) = (sums(&two(None)), sums(&two(Some(2))));
    assert_eq!((twin, back), (Some(whole), Some(raw)));
}

#[test]
fn a_bios_is_eight_kib_the_cpu_can_start_in() {
    let mut bios = vec![0; 0x2000];
    assert!(!can_be_bios(&bios), "all zeros");
    bios[0x1ffd] = 0xdf;
    assert!(!can_be_bios(&bios), "starts in RAM");
    bios[0x1ffd] = 0xe0;
    assert!(can_be_bios(&bios));
    assert!(!can_be_bios(&bios[1..]) && !can_be_bios(&[0xff; 0x2010]) && !can_be_bios(&[]));
}

// From the review of the automatic changes by Codex.

#[test]
fn a_header_check_cannot_redirect_a_running_write() {
    let mut f = drive();

    read_bytes(&mut f, 3);
    assert!(f.drive.scanning);

    f.cpu_write(0x4025, 0x69);
    f.cpu_write(0x4024, 0x5a);

    for _ in 0..150 {
        f.cpu_clock();
    }

    let p = f.drive.position;
    let other = f.side_len + p;
    let before = f.disk[other];

    assert_eq!(f.disk[p - 1], 0x5a);
    assert_ne!(before, 0x5a);

    f.bios_hook(&[
        1, b'T', b'S', b'T', b' ', 0xff, 1, 0xff, 0xff, 0xff,
    ]);

    for _ in 0..150 {
        f.cpu_clock();
    }

    assert_eq!(f.disk[other], before, "write crossed onto side B");
    assert_eq!(f.inserted, Some(0));
}

#[test]
fn identical_sparse_polling_is_not_evidence_of_a_change() {
    let mut real = drive();
    search_in_vain(&mut real);

    for _ in 0..5 {
        real.cpu_read(0x4032, 0);
    }
    frames(&mut real, 1);
    assert_eq!(real.disk_question(), Some(0));

    let mut copy = real.clone();
    copy.start_disk_trial();

    frames(&mut real, 80);
    frames(&mut copy, 80);

    assert_eq!(real.cpu_read(0x4032, 0) & 7, 2);
    assert_eq!(copy.cpu_read(0x4032, 0) & 7, 2);

    frames(&mut real, 13);
    frames(&mut copy, 13);

    if let Some(side) = copy.disk_wanted() {
        real.set_disk_wanted(side);
    }

    frames(&mut real, 67);
    assert_eq!(real.cpu_read(0x4032, 0) & 1, 0);
    assert_eq!(real.inserted, Some(0));
}

#[test]
fn automatic_change_states_pass_the_v040_pending_check() {
    let mut f = drive();
    search_in_vain(&mut f);
    frames_until_ejected(&mut f, 10);

    f.set_disk_wanted(1);
    assert_eq!(f.cpu_read(0x4032, 0) & 1, 1);

    let state = f.save_state();
    let (wire, _): (Fds, Vec<u8>) =
        crate::mapper::decode(&state).unwrap();

    // v0.4.0, Fds::restore.
    assert!(
        !wire.pending.is_some_and(|(s, n)| {
            s >= wire.sides || n > 1_800_000
        }),
        "v0.4.0 rejects {:?}",
        wire.pending
    );
}

#[test]
fn a_bios_check_does_not_cancel_a_manual_insertion() {
    let mut f = drive();
    let a = [1, b'T', b'S', b'T', b' ', 0xff, 0, 0xff, 0xff, 0xff];

    f.insert_disk(Some(1));
    f.bios_hook(&a);

    assert_eq!(f.inserted, None);
    assert_eq!(f.pending, Some((1, SWAP_CYCLES)));
}

#[test]
fn a_bios_check_respects_an_explicitly_empty_drive() {
    let mut f = drive();
    f.insert_disk(None);

    f.bios_hook(&[0xff; 10]);

    assert_eq!(f.inserted, None);
    assert_eq!(f.pending, None);
    assert_eq!(f.cpu_read(0x4032, 0) & 1, 1);
}

#[test]
fn an_ambiguous_trial_answer_must_still_match_the_header() {
    let mut f = two_disks();
    f.start_disk_trial();

    f.cpu_read(0x4032, 0);
    frames(&mut f, 40);
    f.cpu_read(0x4032, 0);
    frames(&mut f, 40);
    assert_eq!(f.cpu_read(0x4032, 0) & 1, 0);

    let a = [
        0xff, 0xff, 0xff, 0xff, 0xff,
        0xff, 0, 0, 0xff, 0xff,
    ];
    f.bios_hook(&a);
    frames(&mut f, CONFIRM_FRAMES);

    assert_eq!(f.disk_wanted(), Some(2));
}

#[test]
fn old_disk_state_has_a_deterministic_missing_side() {
    let a = side_of(b"AAA");
    let c = side_of(b"CCC");
    let hole = vec![0; SIDE_BYTES];

    let (_, old) = open(&image_of(None, &[&a]));
    let saved = old.save_state();

    let full = image_of(Some(3), &[&a, &hole, &c]);
    let (_, mut fresh) = open(&full);
    let (_, mut played) = open(&full);

    let mut data = played.battery_ram().unwrap().to_vec();
    let at = 2 * (data.len() / 3) + LEAD_IN + 500;
    data[at] = 0x77;
    assert_eq!(played.load_battery_ram(&data), BatteryFit::Exact);

    fresh.load_state(&saved).unwrap();
    played.load_state(&saved).unwrap();

    assert_eq!(
        fresh.battery_ram().unwrap()[at],
        played.battery_ram().unwrap()[at]
    );
}

#[test]
fn slow_background_polling_is_not_a_missed_change() {
    let mut f = drive();
    f.inserted = Some(1);
    f.attempt = Some(1);
    f.searched = Some(0);

    for poll in 1..=MISSED_CHECKS + 1 {
        f.frame = f.frame.wrapping_add(1);
        f.count_frame();

        assert_eq!(
            f.cpu_read(0x4032, 0) & 1,
            0,
            "background poll {poll} ejected the disk"
        );
    }
}

#[test]
fn reset_drops_obsolete_retry_evidence() {
    let mut f = drive();
    f.inserted = Some(1);
    f.attempt = Some(1);
    f.searched = Some(0);
    f.checks = MISSED_CHECKS;
    f.last_check = f.frame;

    f.reset(true);

    assert_eq!(f.cpu_read(0x4032, 0) & 1, 0);
    assert_eq!(f.inserted, Some(1));
}

#[test]
fn a_reset_ends_what_the_game_was_waiting_for() {
    let mut fds = drive();
    search_in_vain(&mut fds);
    frames_until_ejected(&mut fds, 10);
    assert!(fds.disk_question().is_some());
    fds.reset(true);
    // It looks at the drive while it starts again, but has not read it yet.
    for _ in 0..200 {
        frames(&mut fds, 1);
        fds.cpu_read(0x4032, 0);
        assert_eq!(fds.disk_question(), None);
    }
    search_in_vain(&mut fds);
    frames_until_ejected(&mut fds, 10);
    assert!(fds.disk_question().is_some());
    // The same for one that keeps looking after a change it has missed.
    fds.set_disk_wanted(1);
    fds.cpu_read(0x4032, 0);
    frames(&mut fds, EMPTY_FRAMES + 1);
    for _ in 0..MISSED_CHECKS {
        fds.cpu_read(0x4032, 0);
    }
    fds.reset(true);
    assert_eq!(fds.cpu_read(0x4032, 0) & 1, 0);
    assert_eq!((fds.inserted, fds.attempt), (Some(1), None));
}

#[test]
fn saturated_poll_counter_cannot_hold_the_drive_empty_forever() {
    let mut f = drive();
    f.inserted = None;
    f.pending = Some((1, 0));
    f.attempt = Some(1);
    f.checks = u32::MAX;
    f.last_check = f.frame;

    let state = f.save_state();

    // Rejecting an impossible state would also be a valid fix.
    if f.load_state(&state).is_err() {
        return;
    }

    for _ in 0..10 {
        frames(&mut f, 1);
        f.cpu_read(0x4032, 0);
    }

    assert_eq!(f.inserted, Some(1));
}

#[test]
fn a_late_answer_survives_until_the_next_valid_poll() {
    let mut f = drive();
    f.searched = Some(0);
    f.checks = CHECKS_TO_ASK;
    f.last_check = f.frame;
    f.next_question = Some(PAUSE_FRAMES);

    assert_eq!(f.disk_question(), Some(ASK_FRAMES));
    f.set_disk_wanted(1);

    frames(&mut f, 40);

    assert_eq!(f.cpu_read(0x4032, 0) & 1, 1);
    assert_eq!(f.disk_inserted(), Some(1));
}

#[test]
fn legacy_empty_drive_respects_the_remaining_frame_phase() {
    let mut f = drive();

    f.inserted = None;
    f.pending = None;
    f.attempt = Some(1);
    f.searched = Some(0);
    f.frame_clock = FRAME_CYCLES - 1;

    let state = f.save_state();
    f.load_state(&state).unwrap();

    f.cpu_clock();

    assert_eq!(f.inserted, Some(0));
    assert_eq!(f.cpu_read(0x4032, 0) & 1, 0);
}

#[test]
fn disabled_legacy_state_cannot_keep_a_question_alive() {
    let mut f = drive();

    f.auto_swap = false;
    f.searched = Some(0);
    f.attempt = Some(0);
    f.next_question = Some(200);

    let state = f.save_state();
    f.load_state(&state).unwrap();

    frames(&mut f, ASK_FRAMES + PAUSE_FRAMES + 1);

    assert_eq!(f.disk_question(), None);
}

#[test]
fn a_copy_that_looks_again_has_not_answered() {
    // It looks every 80 frames, and once while the drive is empty. For a while
    // it seems to have lost interest.
    let mut copy = drive();
    search_in_vain(&mut copy);
    copy.start_disk_trial();
    frames(&mut copy, 40);
    assert_eq!(copy.cpu_read(0x4032, 0) & 1, 1);
    for _ in 0..3 {
        frames(&mut copy, 79);
        assert!(copy.trial.unwrap().went());
        assert_eq!(copy.disk_wanted(), None);
        copy.cpu_read(0x4032, 0);
        assert!(!copy.trial.unwrap().went());
        frames(&mut copy, 1);
        assert_eq!(copy.disk_wanted(), None);
    }
    // Then it really has.
    frames(&mut copy, QUIET_FRAMES + CONFIRM_FRAMES);
    assert_eq!(copy.disk_wanted(), Some(1));
}

#[test]
fn what_a_copy_does_before_it_has_seen_the_empty_drive_is_no_answer() {
    let any = [0xff; 10];
    for by_the_bios in [true, false] {
        for seen in [true, false] {
            let mut copy = drive();
            search_in_vain(&mut copy);
            copy.start_disk_trial();
            if seen {
                copy.cpu_read(0x4032, 0);
            }
            frames(&mut copy, EMPTY_FRAMES + 2);
            // It is in again: that looks like it always did.
            assert_eq!(copy.cpu_read(0x4032, 0) & 1, 0);
            if by_the_bios {
                copy.bios_hook(&any);
            } else {
                read_bytes(&mut copy, 20);
            }
            frames(&mut copy, CONFIRM_FRAMES);
            assert_eq!(copy.disk_wanted(), seen.then_some(1), "BIOS: {by_the_bios}");
        }
    }
}

#[test]
fn the_drive_is_empty_for_as_many_frames_as_ever_also_over_a_saved_state() {
    // The disk goes in as the frame begins, whenever it went out.
    for clock in [0, 1, 12_345, FRAME_CYCLES - 1] {
        for (attempt, frames) in [(1, EMPTY_FRAMES), (2, LONG_EMPTY_FRAMES)] {
            for save_after in [None, Some(0), Some(5 * FRAME_CYCLES), Some(16 * FRAME_CYCLES), Some(17 * FRAME_CYCLES), Some(70 * FRAME_CYCLES)] {
                let mut fds = drive();
                fds.frame_clock = clock;
                fds.goes_in_after(1, frames);
                fds.inserted = None;
                fds.attempt = Some(attempt);
                let all = frames * FRAME_CYCLES - clock;
                for cycle in 0..all {
                    if save_after == Some(cycle) {
                        let state = fds.save_state();
                        fds = drive();
                        fds.load_state(&state).unwrap();
                        assert!(fds.save_state() == state);
                    }
                    assert_eq!(fds.inserted, None, "after {cycle} of {all}");
                    assert!(fds.pending.unwrap().1 <= 1_800_000);
                    fds.cpu_clock();
                }
                assert_eq!((fds.inserted, fds.pending, fds.next_question), (Some(1), None, None));
            }
        }
    }
    // A state that says it takes for ever does not get that.
    let mut fds = drive();
    fds.goes_in_after(1, EMPTY_FRAMES);
    fds.inserted = None;
    fds.next_question = Some(u32::MAX);
    let state = fds.save_state();
    fds.load_state(&state).unwrap();
    frames(&mut fds, EMPTY_FRAMES);
    assert_eq!(fds.inserted, Some(1));
}

#[test]
fn a_game_that_never_reads_what_it_asked_for_gets_ten_changes_the_later_ones_longer() {
    let mut fds = drive();
    search_in_vain(&mut fds);
    let mut empty = Vec::new();
    for _ in 0..15 {
        // It looks once per frame, and the copy says every time that it waits.
        let Some(_) = (0..400).find(|_| {
            frames(&mut fds, 1);
            fds.cpu_read(0x4032, 0);
            fds.disk_question().is_some()
        }) else { break };
        let side = 1 - fds.inserted.unwrap();
        fds.set_disk_wanted(side);
        assert_eq!(fds.cpu_read(0x4032, 0) & 1, 1);
        empty.push((0..).take_while(|_| { frames(&mut fds, 1); fds.inserted.is_none() }).count() as u32 + 1);
        assert_eq!(fds.inserted, Some(side));
    }
    assert_eq!(empty.len(), MAX_ATTEMPTS as usize);
    assert_eq!((empty[0], &empty[1..]), (EMPTY_FRAMES, &[LONG_EMPTY_FRAMES; 9][..]));
    // Once it reads the disk, everything starts again.
    search_in_vain(&mut fds);
    frames_until_ejected(&mut fds, 10);
    assert_eq!((fds.disk_question().is_some(), fds.attempt), (true, None));
}

#[test]
fn sides_count_as_they_are_now_not_as_they_were_in_the_image() {
    // The third one can't be read in the image. A copying program writes a
    // disk to it, and wipes the second.
    let [a, b, c] = [b"AAA", b"BBB", b"CCC"].map(side_of);
    let (info, _) = open(&image_of(None, &[&a]));
    let image = image_of(Some(4), &[&a, &b, &[0; SIDE_BYTES], &c]);
    let mut fds = Fds::new(&info, &disk_sides(&image).unwrap().0).unwrap();
    fds.start_disk_trial();
    assert_eq!(fds.pending.map(|(side, _)| side), Some(1));
    let len = fds.side_len;
    fds.disk.copy_within(len..2 * len, 2 * len);
    fds.disk[len..2 * len].fill(0);
    fds.inserted = Some(0);
    fds.pending = None;
    fds.start_disk_trial();
    assert_eq!(fds.pending.map(|(side, _)| side), Some(2));
    let mut fds = Fds { trial: None, inserted: Some(0), pending: None, ..fds };
    fds.bios_hook(&[0, b'B', b'B', b'B', 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]);
    assert_eq!(fds.inserted, Some(2));
}

/// The board with an automatic change to side B under way, the `attempt`th.
fn changing(attempt: u32) -> Fds {
    let mut fds = drive();
    fds.inserted = None;
    fds.attempt = Some(attempt);
    fds.searched = Some(0);
    fds.goes_in_after(1, if attempt == 1 { EMPTY_FRAMES } else { LONG_EMPTY_FRAMES });
    fds
}

fn frames_until_in(fds: &mut Fds) -> u32 {
    (1..500).find(|_| { frames(fds, 1); fds.inserted.is_some() }).unwrap()
}

#[test]
fn a_reset_or_a_switch_does_not_cut_a_change_short() {
    let events: [fn(&mut Fds); 4] =
        [|_| {}, |fds| fds.reset(true), |fds| fds.set_auto_disk(true), |fds| fds.set_auto_disk(false)];
    for meanwhile in events {
        for (attempt, all) in [(1, EMPTY_FRAMES), (2, LONG_EMPTY_FRAMES)] {
            for gone in [0, 5, 90] {
                let mut fds = changing(attempt);
                frames(&mut fds, gone.min(all - 1));
                meanwhile(&mut fds);
                assert_eq!(frames_until_in(&mut fds), all - gone.min(all - 1));
            }
        }
    }
    // By hand it takes as long as by hand.
    let mut fds = changing(2);
    fds.insert_disk(Some(1));
    assert_eq!((fds.pending, fds.next_question), (Some((1, SWAP_CYCLES)), None));
}

#[test]
fn states_with_all_of_a_change_in_one_counter_are_brought_up_to_date() {
    for clock in [0, 777, FRAME_CYCLES - 1] {
        for all in [EMPTY_FRAMES, LONG_EMPTY_FRAMES] {
            let mut fds = changing(2);
            fds.frame_clock = clock;
            fds.pending = Some((1, all * FRAME_CYCLES - 1 - clock));
            fds.next_question = Some(60); // Left over from a question.
            let old = fds.save_state();
            fds.load_state(&old).unwrap();
            assert!(fds.pending.unwrap().1 <= SWAP_CYCLES, "v0.4.0 takes it when it is saved again");
            for _ in 0..all * FRAME_CYCLES - clock {
                assert_eq!(fds.inserted, None);
                fds.cpu_clock();
            }
            assert_eq!(fds.inserted, Some(1));
        }
    }
}

#[test]
fn an_answer_is_used_up_by_any_change() {
    // It arrives just when the game has looked long enough to have missed the
    // last change.
    let mut fds = drive();
    fds.inserted = Some(1);
    fds.attempt = Some(MAX_ATTEMPTS - 1);
    fds.searched = Some(0);
    for _ in 0..MISSED_CHECKS {
        assert_eq!(fds.cpu_read(0x4032, 0) & 1, 0);
    }
    fds.wanted = Some(0);
    assert_eq!(fds.cpu_read(0x4032, 0) & 1, 1);
    assert_eq!((fds.inserted, fds.wanted, fds.attempt), (None, None, Some(MAX_ATTEMPTS)));
}

#[test]
fn going_for_the_disk_says_more_than_having_stopped_to_look() {
    let boot = [0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0, 0, 0xff, 0xff];
    let quiet = |mut copy: Fds| {
        copy.start_disk_trial();
        assert_eq!(copy.cpu_read(0x4032, 0) & 1, 1);
        frames(&mut copy, EMPTY_FRAMES + 2);
        assert!(copy.trial.unwrap().went());
        copy
    };
    // Side B would be next, but it asks for side A of either disk.
    let mut copy = quiet(two_disks());
    copy.bios_hook(&boot);
    frames(&mut copy, CONFIRM_FRAMES - 1);
    assert_eq!(copy.disk_wanted(), None);
    frames(&mut copy, 1);
    assert_eq!(copy.disk_wanted(), Some(2));
    // It reads the disk. That it looks at the drive after that takes nothing back.
    let mut copy = quiet(drive());
    read_bytes(&mut copy, 20);
    copy.cpu_read(0x4032, 0);
    frames(&mut copy, CONFIRM_FRAMES);
    assert_eq!(copy.disk_wanted(), Some(1));
}

#[test]
fn the_bios_gets_the_side_it_asks_for_while_the_head_is_not_over_the_disk() {
    let side = |side| [1, b'T', b'S', b'T', b' ', 0xff, side, 0xff, 0xff, 0xff];
    // During an automatic change, also after a reset.
    for reset in [false, true] {
        let mut fds = changing(1);
        if reset {
            fds.reset(true);
        }
        fds.bios_hook(&side(0));
        assert_eq!((fds.inserted, fds.pending, fds.next_question), (Some(0), None, None));
    }
    // While a disk is on its way in a state of v0.4.0.
    let mut fds = drive();
    fds.inserted = None;
    fds.attempt = Some(5);
    let state = fds.save_state();
    fds.load_state(&state).unwrap();
    fds.bios_hook(&side(1));
    assert_eq!(fds.inserted, Some(1));
    // While the motor starts.
    let mut fds = drive();
    fds.cpu_write(0x4025, 0x45);
    frames(&mut fds, 1);
    assert!(!fds.disk_at_rest() && !fds.drive.scanning);
    fds.bios_hook(&side(1));
    assert_eq!(fds.inserted, Some(1));
    // Not while the player has it, also in a loaded state.
    for to in [Some(1), None] {
        let mut fds = drive();
        fds.insert_disk(to);
        let state = fds.save_state();
        fds.load_state(&state).unwrap();
        fds.bios_hook(&side(0));
        assert_eq!((fds.inserted, fds.pending.map(|(side, _)| side)), (None, to));
    }
}

#[test]
fn importing_a_disk_cancels_the_previous_write() {
    let mut f = drive();

    // Pass the three headers, their marks, CRCs and gaps,
    // then the data block's mark and type byte.
    let n = 56 + 2 + 16 + 3 * (3 + BLOCK_GAP) + 2;
    assert_eq!(read_bytes(&mut f, n).len(), n);

    let p = f.drive.position;
    assert_eq!(f.battery_ram().unwrap()[p], 0xa0);

    f.cpu_write(0x4025, 0x69);
    f.cpu_write(0x4024, 0x5a);
    for _ in 0..149 {
        f.cpu_clock();
    }

    let incoming = f.battery_ram().unwrap().to_vec();
    assert!(!f.is_battery_of_another_game(&incoming));
    assert_eq!(f.load_battery_ram(&incoming), BatteryFit::Exact);

    f.reset(true);
    for _ in 0..8 {
        f.cpu_clock();
    }

    assert_eq!(f.battery_ram().unwrap()[p], 0xa0);
}

#[test]
fn old_layout_import_still_checks_the_disk_label() {
    let [a, b, c] = [b"AAA", b"BBB", b"CCC"].map(side_of);
    let empty = vec![0; SIDE_BYTES];
    let (_, game) = open(&image_of(Some(3), &[&a, &empty, &c]));
    let (_, own) = open(&a);
    let (_, foreign) = open(&b);

    assert!(!game.is_battery_of_another_game(
        own.battery_ram().unwrap()
    ));
    assert!(game.is_battery_of_another_game(
        foreign.battery_ram().unwrap()
    ));
}
