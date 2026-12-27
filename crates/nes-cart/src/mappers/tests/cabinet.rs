use super::*;

/// An arcade cabinet has four nametables of its own with every board, also with
/// one that never was in a cabinet: headers are often wrong, and no game file
/// may end the player.
#[test]
fn any_board_runs_in_a_cabinet() {
    let mut random = 0x2468_ace1u32;
    let mut next = || {
        random ^= random << 13;
        random ^= random >> 17;
        random ^= random << 5;
        random >> 3
    };
    for &mapper in crate::SUPPORTED {
        for (sub, chr) in [(0, 4), (0, 0), (1, 4), (2, 4)] {
            let mut image = image(mapper, sub, 8, chr);
            image[7] |= 1;
            let Ok(info) = parse(&image) else { continue };
            let Ok(mut cart) = create(&info) else { continue };
            for page in 0..4 {
                cart.ppu_write(0x2000 + page * 0x400, page as u8 + 1);
            }
            for _ in 0..3000 {
                let address = [0x4020, 0x5000, 0x6000, 0x8000][next() as usize % 4] | next() as u16 & 0x7fff;
                cart.cpu_write(address, next() as u8);
                cart.cpu_clock();
                cart.ppu_read(next() as u16 & 0x2fff);
            }
        }
    }
}

/// Bit 4 of $E000 puts CHR ROM in the place of the console's nametables. A
/// cabinet has its own, and the board's wires for that lead nowhere.
#[test]
fn a_sunsoft_4_leaves_the_nametables_of_a_cabinet_alone() {
    let mut image = image(68, 0, 8, 32);
    image[7] |= 1;
    let mut cart = create(&parse(&image).unwrap()).unwrap();
    for page in 0..4 {
        cart.ppu_write(0x2000 + page * 0x400, page as u8 + 1);
    }
    for (address, value) in [(0xc000, 1), (0xd000, 2), (0xe000, 0x10), (0xe000, 0x13), (0xc000, 3)] {
        cart.cpu_write(address, value);
        assert_eq!([0, 1, 2, 3].map(|page| cart.ppu_read(0x2000 + page * 0x400)), [1, 2, 3, 4]);
    }
}
