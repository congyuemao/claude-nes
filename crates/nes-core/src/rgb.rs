//! Colours of the RGB PPUs in arcade cabinets. They have no composite signal
//! to decode: each colour is three 3-bit levels from a ROM inside the chip.
//! Reference: NESdev wiki, "PPU palettes".
//!
//! The PPU puts the number of its palette above the nine bits of every pixel
//! in the frame buffer, so whoever turns a frame into colours can tell.

use std::sync::LazyLock;

/// Where the palette's number starts in a pixel. 0 is the composite 2C02.
pub(crate) const SHIFT: u32 = 9;
/// 1 is the RP2C03 (and RC2C05), 2 to 5 are the RP2C04-0001 to -0004.
pub(crate) const PALETTES: u16 = 5;

/// Red, green and blue of each colour, one octal digit each.
#[rustfmt::skip]
const LEVELS: [[u16; 64]; PALETTES as usize] = [
    [
        0o333, 0o014, 0o006, 0o326, 0o403, 0o503, 0o510, 0o420, 0o320, 0o120, 0o031, 0o040, 0o022, 0o000, 0o000, 0o000,
        0o555, 0o036, 0o027, 0o407, 0o507, 0o704, 0o700, 0o630, 0o430, 0o140, 0o040, 0o053, 0o044, 0o000, 0o000, 0o000,
        0o777, 0o357, 0o447, 0o637, 0o707, 0o737, 0o740, 0o750, 0o660, 0o360, 0o070, 0o276, 0o077, 0o000, 0o000, 0o000,
        0o777, 0o567, 0o657, 0o757, 0o747, 0o755, 0o764, 0o772, 0o773, 0o572, 0o473, 0o276, 0o467, 0o000, 0o000, 0o000,
    ],
    [
        0o755, 0o637, 0o700, 0o447, 0o044, 0o120, 0o222, 0o704, 0o777, 0o333, 0o750, 0o503, 0o403, 0o660, 0o320, 0o777,
        0o357, 0o653, 0o310, 0o360, 0o467, 0o657, 0o764, 0o027, 0o760, 0o276, 0o000, 0o200, 0o666, 0o444, 0o707, 0o014,
        0o003, 0o567, 0o757, 0o070, 0o077, 0o022, 0o053, 0o507, 0o000, 0o420, 0o747, 0o510, 0o407, 0o006, 0o740, 0o000,
        0o000, 0o140, 0o555, 0o031, 0o572, 0o326, 0o770, 0o630, 0o020, 0o036, 0o040, 0o111, 0o773, 0o737, 0o430, 0o473,
    ],
    [
        0o000, 0o750, 0o430, 0o572, 0o473, 0o737, 0o044, 0o567, 0o700, 0o407, 0o773, 0o747, 0o777, 0o637, 0o467, 0o040,
        0o020, 0o357, 0o510, 0o666, 0o053, 0o360, 0o200, 0o447, 0o222, 0o707, 0o003, 0o276, 0o657, 0o320, 0o000, 0o326,
        0o403, 0o764, 0o740, 0o757, 0o036, 0o310, 0o555, 0o006, 0o507, 0o760, 0o333, 0o120, 0o027, 0o000, 0o660, 0o777,
        0o653, 0o111, 0o070, 0o630, 0o022, 0o014, 0o704, 0o140, 0o000, 0o077, 0o420, 0o770, 0o755, 0o503, 0o031, 0o444,
    ],
    [
        0o507, 0o737, 0o473, 0o555, 0o040, 0o777, 0o567, 0o120, 0o014, 0o000, 0o764, 0o320, 0o704, 0o666, 0o653, 0o467,
        0o447, 0o044, 0o503, 0o027, 0o140, 0o430, 0o630, 0o053, 0o333, 0o326, 0o000, 0o006, 0o700, 0o510, 0o747, 0o755,
        0o637, 0o020, 0o003, 0o770, 0o111, 0o750, 0o740, 0o777, 0o360, 0o403, 0o357, 0o707, 0o036, 0o444, 0o000, 0o310,
        0o077, 0o200, 0o572, 0o757, 0o420, 0o070, 0o660, 0o222, 0o031, 0o000, 0o657, 0o773, 0o407, 0o276, 0o760, 0o022,
    ],
    [
        0o430, 0o326, 0o044, 0o660, 0o000, 0o755, 0o014, 0o630, 0o555, 0o310, 0o070, 0o003, 0o764, 0o770, 0o040, 0o572,
        0o737, 0o200, 0o027, 0o747, 0o000, 0o222, 0o510, 0o740, 0o653, 0o053, 0o447, 0o140, 0o403, 0o000, 0o473, 0o357,
        0o503, 0o031, 0o420, 0o006, 0o407, 0o507, 0o333, 0o704, 0o022, 0o666, 0o036, 0o020, 0o111, 0o773, 0o444, 0o707,
        0o757, 0o777, 0o320, 0o700, 0o760, 0o276, 0o777, 0o467, 0o000, 0o750, 0o637, 0o567, 0o360, 0o657, 0o077, 0o120,
    ],
];

/// Unlike the 2C02, which darkens the other two, emphasis turns the
/// emphasized channel all the way up.
fn color(levels: u16, emphasis: usize) -> u32 {
    let channel = |shift: u32, bit: usize| {
        let level = if emphasis >> bit & 1 != 0 { 7 } else { u32::from(levels) >> shift & 7 };
        (level * 255 + 3) / 7
    };
    channel(6, 0) << 16 | channel(3, 1) << 8 | channel(0, 2)
}

static PALETTE: LazyLock<[[u32; 512]; PALETTES as usize]> =
    LazyLock::new(|| LEVELS.map(|levels| std::array::from_fn(|i| color(levels[i & 63], i >> 6))));

/// The 512 colours (0xRRGGBB) for a frame that contains `pixel`, or `None`
/// if it comes from a 2C02 and has to be decoded from composite video.
pub fn palette(pixel: u16) -> Option<&'static [u32; 512]> {
    PALETTE.get(usize::from(pixel >> SHIFT).checked_sub(1)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The wiki also gives the RP2C04s as an order of one master palette,
    /// which shares most of its colours with the RP2C03.
    #[rustfmt::skip]
    const MASTER: [u16; 64] = [
        0o333, 0o014, 0o006, 0o326, 0o403, 0o503, 0o510, 0o420, 0o320, 0o120, 0o031, 0o040, 0o022, 0o111, 0o003, 0o020,
        0o555, 0o036, 0o027, 0o407, 0o507, 0o704, 0o700, 0o630, 0o430, 0o140, 0o040, 0o053, 0o044, 0o222, 0o200, 0o310,
        0o777, 0o357, 0o447, 0o637, 0o707, 0o737, 0o740, 0o750, 0o660, 0o360, 0o070, 0o276, 0o077, 0o444, 0o000, 0o000,
        0o777, 0o567, 0o657, 0o757, 0o747, 0o755, 0o764, 0o770, 0o773, 0o572, 0o473, 0o276, 0o467, 0o666, 0o653, 0o760,
    ];
    #[rustfmt::skip]
    const ORDER: [[u8; 64]; 4] = [
        [
            0x35, 0x23, 0x16, 0x22, 0x1C, 0x09, 0x1D, 0x15, 0x20, 0x00, 0x27, 0x05, 0x04, 0x28, 0x08, 0x20,
            0x21, 0x3E, 0x1F, 0x29, 0x3C, 0x32, 0x36, 0x12, 0x3F, 0x2B, 0x2E, 0x1E, 0x3D, 0x2D, 0x24, 0x01,
            0x0E, 0x31, 0x33, 0x2A, 0x2C, 0x0C, 0x1B, 0x14, 0x2E, 0x07, 0x34, 0x06, 0x13, 0x02, 0x26, 0x2E,
            0x2E, 0x19, 0x10, 0x0A, 0x39, 0x03, 0x37, 0x17, 0x0F, 0x11, 0x0B, 0x0D, 0x38, 0x25, 0x18, 0x3A,
        ],
        [
            0x2E, 0x27, 0x18, 0x39, 0x3A, 0x25, 0x1C, 0x31, 0x16, 0x13, 0x38, 0x34, 0x20, 0x23, 0x3C, 0x0B,
            0x0F, 0x21, 0x06, 0x3D, 0x1B, 0x29, 0x1E, 0x22, 0x1D, 0x24, 0x0E, 0x2B, 0x32, 0x08, 0x2E, 0x03,
            0x04, 0x36, 0x26, 0x33, 0x11, 0x1F, 0x10, 0x02, 0x14, 0x3F, 0x00, 0x09, 0x12, 0x2E, 0x28, 0x20,
            0x3E, 0x0D, 0x2A, 0x17, 0x0C, 0x01, 0x15, 0x19, 0x2E, 0x2C, 0x07, 0x37, 0x35, 0x05, 0x0A, 0x2D,
        ],
        [
            0x14, 0x25, 0x3A, 0x10, 0x0B, 0x20, 0x31, 0x09, 0x01, 0x2E, 0x36, 0x08, 0x15, 0x3D, 0x3E, 0x3C,
            0x22, 0x1C, 0x05, 0x12, 0x19, 0x18, 0x17, 0x1B, 0x00, 0x03, 0x2E, 0x02, 0x16, 0x06, 0x34, 0x35,
            0x23, 0x0F, 0x0E, 0x37, 0x0D, 0x27, 0x26, 0x20, 0x29, 0x04, 0x21, 0x24, 0x11, 0x2D, 0x2E, 0x1F,
            0x2C, 0x1E, 0x39, 0x33, 0x07, 0x2A, 0x28, 0x1D, 0x0A, 0x2E, 0x32, 0x38, 0x13, 0x2B, 0x3F, 0x0C,
        ],
        [
            0x18, 0x03, 0x1C, 0x28, 0x2E, 0x35, 0x01, 0x17, 0x10, 0x1F, 0x2A, 0x0E, 0x36, 0x37, 0x0B, 0x39,
            0x25, 0x1E, 0x12, 0x34, 0x2E, 0x1D, 0x06, 0x26, 0x3E, 0x1B, 0x22, 0x19, 0x04, 0x2E, 0x3A, 0x21,
            0x05, 0x0A, 0x07, 0x02, 0x13, 0x14, 0x00, 0x15, 0x0C, 0x3D, 0x11, 0x0F, 0x0D, 0x38, 0x2D, 0x24,
            0x33, 0x20, 0x08, 0x16, 0x3F, 0x2B, 0x20, 0x3C, 0x2E, 0x27, 0x23, 0x31, 0x29, 0x32, 0x2C, 0x09,
        ],
    ];

    #[test]
    fn the_2c04_tables_agree_with_the_wikis_other_form() {
        for (table, order) in LEVELS[1..].iter().zip(ORDER) {
            for (i, (&levels, from)) in table.iter().zip(order).enumerate() {
                assert_eq!(levels, MASTER[usize::from(from)], "color {i:02X}");
            }
        }
        for (i, (&c03, &c04)) in LEVELS[0].iter().zip(&MASTER).enumerate() {
            // The additions, and "the bright yellow more pure".
            let differs = i % 16 >= 13 || i == 0x37;
            assert!(differs || c03 == c04, "color {i:02X}");
        }
    }

    #[test]
    fn levels_and_emphasis_become_bytes() {
        let c03 = palette(1 << SHIFT).unwrap();
        assert_eq!([c03[0x0F], c03[0x30], c03[0x00]], [0, 0xFF_FFFF, 0x6D_6D6D]);
        assert_eq!(c03[0x01], 0x00_2492); // 0, 1/7 and 4/7 of 255
        // Red, green, blue: the channel goes to the top, the others stay.
        assert_eq!(c03[0x01 | 1 << 6], 0xFF_2492);
        assert_eq!(c03[0x01 | 2 << 6], 0x00_FF92);
        assert_eq!(c03[0x01 | 4 << 6], 0x00_24FF);
        assert_eq!(c03[0x01 | 7 << 6], 0xFF_FFFF);
        // The same number, another PPU.
        let shown: Vec<u32> = (1..=PALETTES).map(|n| palette(n << SHIFT | 0x1FF).unwrap()[0x08]).collect();
        assert_eq!(shown, [0x6D_4900, 0xFF_FFFF, 0xFF_0000, 0x00_2492, 0xB6_B6B6]);
        assert!(palette(0x1FF).is_none());
        assert!(palette((PALETTES + 1) << SHIFT).is_none());
    }
}
