//! The eight sprite output units: an X counter, two pattern shifters and the
//! attributes each. They all step on every visible dot, so they are kept field
//! by field, one byte per slot, to let whole rows of eight update at once.
//!
//! Save states hold them slot by slot (`SpriteSlot`).

const HIGH_BITS: u64 = 0x8080_8080_8080_8080;

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Default)]
struct SpriteSlot {
    x: u8,
    counting: bool,
    lo: u8,
    hi: u8,
    attr: u8,
    is_sprite0: bool,
}

/// An opaque sprite pixel: colour 1-3, attribute byte, and whether it is sprite 0's.
#[derive(Clone, Copy)]
pub(super) struct SpritePixel {
    pub color: u8,
    pub attr: u8,
    pub is_sprite0: bool,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Default)]
#[serde(from = "[SpriteSlot; 8]", into = "[SpriteSlot; 8]")]
pub(super) struct SpriteSlots {
    /// Dots until the slot starts to output.
    x: [u8; 8],
    /// $FF while the X counter runs, else 0. A running counter can be zero for
    /// a dot: when rendering comes on in the middle of the pre-render line's
    /// sprite fetches, X is loaded over a count left from the last line.
    counting: [u8; 8],
    lo: [u8; 8],
    hi: [u8; 8],
    attr: [u8; 8],
    is_sprite0: [bool; 8],
}

impl From<[SpriteSlot; 8]> for SpriteSlots {
    fn from(slots: [SpriteSlot; 8]) -> Self {
        Self {
            x: slots.map(|s| s.x),
            counting: slots.map(|s| if s.counting { 0xFF } else { 0 }),
            lo: slots.map(|s| s.lo),
            hi: slots.map(|s| s.hi),
            attr: slots.map(|s| s.attr),
            is_sprite0: slots.map(|s| s.is_sprite0),
        }
    }
}

impl From<SpriteSlots> for [SpriteSlot; 8] {
    fn from(s: SpriteSlots) -> Self {
        std::array::from_fn(|i| SpriteSlot {
            x: s.x[i],
            counting: s.counting[i] != 0,
            lo: s.lo[i],
            hi: s.hi[i],
            attr: s.attr[i],
            is_sprite0: s.is_sprite0[i],
        })
    }
}

impl SpriteSlots {
    pub fn load(&mut self, slot: usize, x: u8, attr: u8, is_sprite0: bool) {
        self.x[slot] = x;
        self.attr[slot] = attr;
        self.is_sprite0[slot] = is_sprite0;
    }

    pub fn load_pattern(&mut self, slot: usize, high: bool, pixels: u8) {
        if high {
            self.hi[slot] = pixels;
        } else {
            self.lo[slot] = pixels;
        }
    }

    /// Let the X counters run from the values loaded for the coming line.
    pub fn start(&mut self) {
        self.counting = self.x.map(|x| if x != 0 { 0xFF } else { 0 });
    }

    /// Advance every slot by one dot and return the first opaque pixel. The
    /// shifters only move while rendering is on; the counters always do.
    #[inline]
    pub fn clock(&mut self, shifting: bool) -> Option<SpritePixel> {
        // 1 in every byte that is not zero.
        let nonzero = |bytes: u64| ((((bytes & !HIGH_BITS) + !HIGH_BITS) | bytes) & HIGH_BITS) >> 7;
        let counting = u64::from_le_bytes(self.counting);
        let x = u64::from_le_bytes(self.x);
        let x = x.wrapping_sub(counting & nonzero(x)); // no byte borrows from the next
        self.x = x.to_le_bytes();
        self.counting = (counting & nonzero(x).wrapping_mul(0xFF)).to_le_bytes();

        let (lo, hi) = (u64::from_le_bytes(self.lo), u64::from_le_bytes(self.hi));
        if !shifting || lo | hi == 0 {
            return None;
        }
        let shift = |bits: u64| (bits & counting) | (((bits & !HIGH_BITS) << 1) & !counting);
        self.lo = shift(lo).to_le_bytes();
        self.hi = shift(hi).to_le_bytes();
        let opaque = (lo | hi) & !counting & HIGH_BITS;
        if opaque == 0 {
            return None;
        }
        let slot = opaque.trailing_zeros() as usize / 8;
        let bit = 8 * slot + 7;
        Some(SpritePixel {
            color: (lo >> bit & 1) as u8 | ((hi >> bit & 1) as u8) << 1,
            attr: self.attr[slot],
            is_sprite0: self.is_sprite0[slot],
        })
    }

    /// Advance eight dots at once if no slot has a pixel to show in them.
    #[inline]
    pub fn skip_eight(&mut self) -> bool {
        let mut shows = 0;
        for i in 0..8 {
            let waits = if self.x[i] >= 8 { self.counting[i] } else { 0 };
            shows |= (self.lo[i] | self.hi[i]) & !waits;
        }
        if shows != 0 {
            return false;
        }
        for i in 0..8 {
            self.x[i] = self.x[i].saturating_sub(8 & self.counting[i]);
            self.counting[i] = if self.x[i] != 0 { self.counting[i] } else { 0 };
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One dot of one slot at a time, as the hardware is described.
    fn reference(slots: &mut [SpriteSlot; 8], shifting: bool) -> Option<(u8, u8, bool)> {
        let mut pixel = None;
        for slot in slots {
            if slot.counting {
                slot.x = slot.x.saturating_sub(1);
                slot.counting = slot.x != 0;
            } else if shifting {
                let color = (slot.lo >> 7) | ((slot.hi >> 6) & 2);
                if color != 0 && pixel.is_none() {
                    pixel = Some((color, slot.attr, slot.is_sprite0));
                }
                slot.lo <<= 1;
                slot.hi <<= 1;
            }
        }
        pixel
    }

    fn bytes(slots: [SpriteSlot; 8]) -> Vec<u8> {
        bincode::serialize(&slots).unwrap()
    }

    #[test]
    fn eight_slots_at_once_match_one_at_a_time() {
        let mut random = 0x9e37_79b9u32;
        let mut next = move || {
            random ^= random << 13;
            random ^= random >> 17;
            random ^= random << 5;
            (random >> 11) as u8
        };
        for round in 0..2000 {
            let mut slow = [SpriteSlot::default(); 8];
            for slot in &mut slow {
                // Few and early sprites, so that every case comes up.
                let x = if round % 3 == 0 { next() } else { next() & 15 };
                let shown = next() & 1 != 0;
                *slot = SpriteSlot {
                    x,
                    counting: x != 0 || next() & 7 == 0,
                    lo: if shown { next() } else { 0 },
                    hi: if shown { next() } else { 0 },
                    attr: next(),
                    is_sprite0: next() & 1 != 0,
                };
            }
            let mut fast = SpriteSlots::from(slow);
            for _ in 0..34 {
                let shifting = round % 5 != 0 || next() & 1 != 0;
                let before = fast;
                if shifting && fast.skip_eight() {
                    for _ in 0..8 {
                        assert!(reference(&mut slow, true).is_none());
                    }
                    let mut stepped = before;
                    for _ in 0..8 {
                        assert!(stepped.clock(true).is_none());
                    }
                    // Dots without a pixel may still shift zeros in.
                    assert_eq!(bytes(stepped.into()), bytes(fast.into()));
                } else {
                    let pixel = fast.clock(shifting).map(|p| (p.color, p.attr, p.is_sprite0));
                    assert_eq!(pixel, reference(&mut slow, shifting));
                }
                assert_eq!(bytes(fast.into()), bytes(slow));
            }
        }
    }
}
