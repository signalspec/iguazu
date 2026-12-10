use std::fmt;

use serde::{Deserialize, Serialize};
use num_traits::Zero;

use crate::ElementSize;

/// The position and width of a bit field within a 64-bit value.
///
/// Internally stored as offsets from the MSB for efficient extraction via bit shifts.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "JsonBitField", into = "JsonBitField")]
pub struct BitField {
    // Invariant: `shr < 64 && shl <= shr`
    shl: u8,
    shr: u8,
}

impl BitField {
    pub const U8: Self = Self { shl: 56, shr: 56 };
    pub const U16: Self = Self { shl: 48, shr: 48 };
    pub const U32: Self = Self { shl: 32, shr: 32 };
    pub const U64: Self = Self { shl: 0, shr: 0 };

    #[inline]
    pub fn single_bit_fields() -> impl Iterator<Item = BitField> {
        (0..64).map(|b| Self { shl: 63 - b, shr: 63 })
    }

    #[inline]
    pub fn new(pos: u8, bits: u8) -> Option<Self> {
        if bits == 0 {
            return None;
        }
        let shr = 64u8.checked_sub(bits)?;
        let shl = shr.checked_sub(pos)?;
        Some(Self { shl, shr })
    }

    #[inline]
    pub fn width(&self) -> u8 {
        64 - self.shr
    }

    #[inline]
    pub fn pos(&self) -> u8 {
        self.shr - self.shl
    }

    #[inline]
    pub fn zext(&self, value: u64) -> u64 {
        (value << self.shl) >> self.shr
    }

    #[inline]
    pub fn sext(&self, value: u64) -> i64 {
        ((value << self.shl) as i64) >> self.shr
    }

    #[inline]
    pub fn mask(&self) -> u64 {
        (u64::MAX << self.shr) >> self.shl
    }

    pub(crate) fn range(&self) -> impl Iterator<Item = u8> {
        (0..self.width()).map(|b| b + self.pos())
    }
}

impl fmt::Debug for BitField {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BitField")
            .field("pos", &self.pos())
            .field("bits", &self.width())
            .finish()
    }
}

impl From<ElementSize> for BitField {
    fn from(e: ElementSize) -> Self {
        match e {
            ElementSize::U8 => Self::U8,
            ElementSize::U16 => Self::U16,
            ElementSize::U32 => Self::U32,
            ElementSize::U64 => Self::U64,
        }
    }
}

#[derive(Serialize, Deserialize)]
struct JsonBitField {
    #[serde(default, skip_serializing_if = "Zero::is_zero")]
    pos: u8,
    bits: u8,
}

impl TryFrom<JsonBitField> for BitField {
    type Error = &'static str;

    fn try_from(r: JsonBitField) -> Result<Self, Self::Error> {
        Self::new(r.pos, r.bits).ok_or_else(|| {
            "bits must be in 1..=64 and pos + bits <= 64"
        })
    }
}

impl From<BitField> for JsonBitField {
    fn from(b: BitField) -> Self {
        JsonBitField {
            pos: b.pos(),
            bits: b.width(),
        }
    }
}

#[test]
fn width_exhaustive() {
    for pos in 0..=63 {
        for bits in 1..=(64 - pos) {
            let field = BitField::new(pos, bits).unwrap();
            assert_eq!(field.pos(), pos);
            assert_eq!(field.width(), bits);
            assert_eq!(field.zext(1 << pos), 1);

            assert_eq!(field.zext(u64::MAX).trailing_zeros() as u8, 0);
            assert_eq!(field.zext(u64::MAX).count_ones() as u8, bits);

            assert_eq!(field.sext(u64::MAX), -1);

            assert_eq!(field.mask().count_ones() as u8, bits);
            assert_eq!(field.mask().trailing_zeros() as u8, pos);
        }
    }
}

#[test]
fn invalid() {
    assert!(BitField::new(0, 0).is_none());
    assert!(BitField::new(64, 0).is_none());
    assert!(BitField::new(1, 64).is_none());
    assert!(BitField::new(64, 1).is_none());

}

#[test]
fn single_bit_fields() {
    use itertools::Itertools;
    for (field, pos) in BitField::single_bit_fields().zip_eq(0..64) {
        assert_eq!(field.pos(), pos);
        assert_eq!(field.width(), 1);
        assert_eq!(field.zext(1 << pos), 1);
        assert_eq!(field.mask(), 1 << pos);
    }
}
