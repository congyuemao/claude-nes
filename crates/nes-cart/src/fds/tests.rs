use super::drive::REWIND_CYCLES;
use super::image::{disk_sides, surface, BLOCK_GAP, LEAD_IN, SIDE_BYTES};
use super::swap::{ARM_FRAMES, EMPTY_FRAMES, SUCCESSIVE_CHECKS};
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
    let mut fds = Fds::new(&info, &disk_sides(&disk).unwrap()).unwrap();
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

#[test]
fn after_a_fruitless_search_a_polling_game_gets_side_a_back_and_the_bios_check_picks_its_side() {
    let mut fds = drive();
    // A game checking the drive every frame during play keeps its disk.
    for _ in 0..200 {
        frames(&mut fds, 1);
        assert_eq!(fds.cpu_read(0x4032, 0) & 1, 0);
    }
    // The BIOS searches the whole side: the head reaches its end.
    read_bytes(&mut fds, 1);
    while fds.drive.motor {
        fds.cpu_clock();
    }
    // 77 frames later, steady checks eject the disk...
    frames(&mut fds, ARM_FRAMES);
    let mut ejected_after = None;
    for check in 0..30 {
        frames(&mut fds, 1);
        if fds.cpu_read(0x4032, 0) & 1 != 0 {
            ejected_after = Some(check);
            break;
        }
    }
    assert_eq!(ejected_after, Some(SUCCESSIVE_CHECKS + 1), "a first check, then more than 20");
    // ...side A goes back in 77 frames later...
    frames(&mut fds, EMPTY_FRAMES);
    assert_eq!(fds.disk_inserted(), Some(0));
    // ...and the BIOS header check asking for side B inserts it.
    fds.bios_hook(&[0x01, b'T', b'S', b'T', b' ', 0xff, 1, 0xff, 0xff, 0xff]);
    assert_eq!(fds.disk_inserted(), Some(1));
    // Single-sided disks are never ejected.
    let mut one = drive();
    one.sides = 1;
    read_bytes(&mut one, 1);
    while one.drive.motor {
        one.cpu_clock();
    }
    frames(&mut one, ARM_FRAMES);
    for _ in 0..60 {
        frames(&mut one, 1);
        assert_eq!(one.cpu_read(0x4032, 0) & 1, 0);
    }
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
    fds.eject_in = Some(0);
    fds.checks = SUCCESSIVE_CHECKS;
    fds.last_check = 1;
    fds.frame = 1;
    fds.insert_disk(Some(1));
    assert_eq!((fds.checks, fds.last_check), (0, 0));
    for _ in 0..30 {
        fds.cpu_read(0x4032, 0);
    }
    assert_eq!(fds.disk_inserted(), Some(1));
    fds.insert_in = Some(1);
    fds.restart_in = Some(1);
    fds.insert_disk(None);
    fds.count_frame();
    assert_eq!(fds.disk_inserted(), None);
    assert_eq!((fds.eject_in, fds.insert_in, fds.restart_in), (None, None, None));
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
