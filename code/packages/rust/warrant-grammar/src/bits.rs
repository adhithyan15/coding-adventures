//! # `Bits<N>`: the width rule of the hardware profile (VER04w)
//!
//! Slice 2 of GitHub issue #20810 teaches the *parser* the type `Bits<N>`, and
//! nothing more.  The checker, the evaluator and the circuit builder come in later
//! slices, and they will grow this module (`BitsTy`, the operations of VER04w 7).
//! What lives here today is the one fact every one of them shares: the largest width
//! a `Bits` value may have, and the one safe way to turn a width *as written* into a
//! width a program can use.
//!
//! ```text
//!   Bits<1>  .. Bits<16>     a width: a literal in 1 ..= MAX_BITS_WIDTH
//!   Bits<0>  Bits<17>        W0811: outside the range
//!   Bits<W>  Bits            W0811: not a literal / no argument
//! ```
//!
//! ## Why the range check comes before any narrowing
//!
//! The parser reads a width as a `u64`, because that is the widest integer a token
//! can name.  A width is then stored as a `u32`.  The two steps must happen in this
//! order: **range-check the `u64`, then narrow**.  Written the other way round, the
//! width `4294967297` (that is `2^32 + 1`) would first be truncated to `1`, a valid
//! width, and accepted: `Bits<4294967297>` would silently mean `Bits<1>`.
//!
//! ```text
//!   4294967297 as u32          == 1        (truncates: wrong)
//!   u32::try_from(4294967297)  == Err(..)  (refuses:   right)
//! ```
//!
//! [`checked_width`] does both in the one order that is correct, so no caller has to
//! remember it.

/// The widest `Bits<N>` a document may write (VER04w 3.3).
///
/// Sixteen is what the planned chips need, not a power of two chosen for comfort: a
/// 12-bit program counter, a 14-bit address, a 16-bit two-byte fetch.  Raising it is
/// a one-constant change here (and the sentences of VER04w 3.3, 12 and 13); lowering
/// it later would break documents that were accepted before.  Every bound that
/// depends on the width is written as a function of this constant, never as `16`.
pub const MAX_BITS_WIDTH: u32 = 16;

/// A written width, checked: `Some(w)` if `1 <= written <= MAX_BITS_WIDTH`, else `None`.
///
/// The argument is the `u64` the parser produced.  The comparison is made on the
/// `u64` and the narrowing uses `u32::try_from`, never `as` (VER04w 4.2, "No
/// narrowing before the range check").
///
/// ```text
///   checked_width(4)             == Some(4)
///   checked_width(0)             == None      (a zero-bit vector has no values)
///   checked_width(17)            == None      (over the cap)
///   checked_width(4294967297)    == None      (2^32 + 1 does not wrap to 1)
/// ```
pub fn checked_width(written: u64) -> Option<u32> {
    if written == 0 || written > u64::from(MAX_BITS_WIDTH) {
        return None;
    }
    u32::try_from(written).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cap_is_sixteen() {
        assert_eq!(MAX_BITS_WIDTH, 16);
    }

    #[test]
    fn widths_one_to_the_cap_are_accepted_and_nothing_else() {
        for w in 1..=u64::from(MAX_BITS_WIDTH) {
            assert_eq!(checked_width(w), Some(w as u32));
        }
        assert_eq!(checked_width(0), None);
        assert_eq!(checked_width(u64::from(MAX_BITS_WIDTH) + 1), None);
        assert_eq!(checked_width(32), None);
        assert_eq!(checked_width(64), None);
    }

    #[test]
    fn a_width_that_would_wrap_into_range_is_refused() {
        // Each of these is `k * 2^32 + w` for a valid width `w`: `as u32` would
        // hand back `w`, the range check on the `u64` refuses them all.
        for k in [1u64, 2, 255, u64::from(u32::MAX)] {
            for w in 1..=u64::from(MAX_BITS_WIDTH) {
                assert_eq!(checked_width((k << 32) + w), None, "{k} {w}");
            }
        }
        assert_eq!(checked_width(u64::MAX), None);
    }
}
