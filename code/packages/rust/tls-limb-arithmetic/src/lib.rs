//! # TLS Fixed-Width Limb Arithmetic
//!
//! This crate is the first Rust candidate for the fixed-width unsigned limb
//! equations in `code/specs/tls-fixed-width-limb-arithmetic.md`. One call
//! handles exactly one limb. A caller may chain the returned one-bit carry or
//! borrow across a fixed little-endian limb array, but this crate deliberately
//! does not expose a multi-limb container or a general big integer.
//!
//! ## Supported domain
//!
//! [`LimbWidth`] fixes the only supported bases to 2^4, 2^8, 2^32, and 2^64.
//! Each data operand uses `u64`; values outside the selected width are rejected
//! before arithmetic. [`Bit`] expresses carry and borrow inputs/results without
//! accepting arbitrary integers or unrelated CPU status flags.
//!
//! ## Functional contract
//!
//! For base `B = 2^width`, addition returns `sum` and `carry_out` such that
//! `a + b + carry_in = sum + B * carry_out`. Subtraction returns `difference`
//! and the actual `borrow_out` such that
//! `a - b - borrow_in = difference - B * borrow_out`. `borrow_out == Bit::One`
//! means a borrow occurred; it is not an inverted no-borrow carry.
//!
//! ## Security boundary
//!
//! These operations are specified for functional correctness only. The checked
//! operand paths and subtraction comparison are not advertised as constant
//! time, and this crate has no cryptographic timing or compiler-output claim.

#![forbid(unsafe_code)]

use core::fmt;

/// The only limb widths accepted by this first TLS arithmetic candidate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LimbWidth {
    /// Four-bit limbs, used for exhaustive toy-domain validation.
    W4,
    /// Eight-bit limbs, used for exhaustive byte-sized validation.
    W8,
    /// Thirty-two-bit limbs.
    W32,
    /// Sixty-four-bit limbs.
    W64,
}

impl LimbWidth {
    /// Return this width in bits.
    #[must_use]
    pub const fn bits(self) -> u32 {
        match self {
            Self::W4 => 4,
            Self::W8 => 8,
            Self::W32 => 32,
            Self::W64 => 64,
        }
    }

    /// Return the radix as `u128`, including the 2^64 radix safely.
    const fn radix(self) -> u128 {
        1u128 << self.bits()
    }

    /// Return the final valid limb value as `u64`.
    const fn maximum_limb(self) -> u64 {
        (self.radix() - 1) as u64
    }
}

impl fmt::Display for LimbWidth {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.bits())
    }
}

/// A typed carry-in, borrow-in, carry-out, or borrow-out bit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Bit {
    /// The bit value zero.
    Zero,
    /// The bit value one.
    One,
}

impl Bit {
    /// Return the mathematical integer value, zero or one.
    #[must_use]
    pub const fn value(self) -> u8 {
        match self {
            Self::Zero => 0,
            Self::One => 1,
        }
    }

    const fn as_u128(self) -> u128 {
        self.value() as u128
    }
}

/// Which operand failed the width check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Operand {
    /// The first input, `a`.
    A,
    /// The second input, `b`.
    B,
}

impl fmt::Display for Operand {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::A => formatter.write_str("a"),
            Self::B => formatter.write_str("b"),
        }
    }
}

/// A validated one-limb sum and the true unsigned carry-out bit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AddResult {
    /// The low `width` bits of `a + b + carry_in`.
    pub limb: u64,
    /// One exactly when the unsigned sum is at least `2^width`.
    pub carry_out: Bit,
}

/// A validated one-limb difference and the true unsigned borrow-out bit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SubResult {
    /// The least nonnegative residue of `a - b - borrow_in` modulo `2^width`.
    pub limb: u64,
    /// One exactly when `a < b + borrow_in` as unsigned integers.
    pub borrow_out: Bit,
}

/// An input limb was outside the selected width's unsigned domain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LimbError {
    /// The named operand was at least `2^width`.
    OperandOutOfRange {
        /// The first out-of-range operand (A is checked before B).
        operand: Operand,
        /// The width the caller selected.
        width: LimbWidth,
    },
}

impl fmt::Display for LimbError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OperandOutOfRange { operand, width } => {
                write!(
                    formatter,
                    "operand {operand} is outside the {width}-bit limb domain"
                )
            }
        }
    }
}

impl std::error::Error for LimbError {}

/// Check operand A and then B without including operand values in diagnostics.
fn validate_operands(width: LimbWidth, a: u64, b: u64) -> Result<(), LimbError> {
    if a > width.maximum_limb() {
        return Err(LimbError::OperandOutOfRange {
            operand: Operand::A,
            width,
        });
    }
    if b > width.maximum_limb() {
        return Err(LimbError::OperandOutOfRange {
            operand: Operand::B,
            width,
        });
    }
    Ok(())
}

/// Add two unsigned limbs and a typed one-bit carry-in.
///
/// The `u128` accumulator can represent the largest supported total,
/// `2 * (2^64 - 1) + 1 = 2^65 - 1`. The returned low limb and carry satisfy
/// the full integer reconstruction identity for every accepted input.
///
/// # Errors
///
/// Returns [`LimbError::OperandOutOfRange`] when `a` or `b` is at least the
/// selected width's radix. `a` is checked first if both are invalid.
pub fn add_with_carry(
    width: LimbWidth,
    a: u64,
    b: u64,
    carry_in: Bit,
) -> Result<AddResult, LimbError> {
    validate_operands(width, a, b)?;
    let radix = width.radix();
    let total = u128::from(a) + u128::from(b) + carry_in.as_u128();
    let carry_out = if total >= radix { Bit::One } else { Bit::Zero };
    let limb = (total % radix) as u64;
    Ok(AddResult { limb, carry_out })
}

/// Subtract an unsigned limb and a typed one-bit borrow-in from `a`.
///
/// The outgoing bit reports an actual borrow. The `u128` path can represent
/// `a + radix` through `2^65 - 1` at width 64, so the underflow branch computes
/// the least nonnegative residue without relying on host-width wrapping.
///
/// # Errors
///
/// Returns [`LimbError::OperandOutOfRange`] when `a` or `b` is at least the
/// selected width's radix. `a` is checked first if both are invalid.
pub fn sub_with_borrow(
    width: LimbWidth,
    a: u64,
    b: u64,
    borrow_in: Bit,
) -> Result<SubResult, LimbError> {
    validate_operands(width, a, b)?;
    let radix = width.radix();
    let a_wide = u128::from(a);
    let subtrahend = u128::from(b) + borrow_in.as_u128();
    let (limb, borrow_out) = if a_wide < subtrahend {
        ((a_wide + radix - subtrahend) as u64, Bit::One)
    } else {
        ((a_wide - subtrahend) as u64, Bit::Zero)
    };
    Ok(SubResult { limb, borrow_out })
}

#[cfg(test)]
mod tests {
    use super::{add_with_carry, sub_with_borrow, Bit, LimbError, LimbWidth, Operand};

    #[test]
    fn width_and_bit_accessors_are_exact() {
        assert_eq!(LimbWidth::W4.bits(), 4);
        assert_eq!(LimbWidth::W8.bits(), 8);
        assert_eq!(LimbWidth::W32.bits(), 32);
        assert_eq!(LimbWidth::W64.bits(), 64);
        for (width, bits) in [
            (LimbWidth::W4, 4),
            (LimbWidth::W8, 8),
            (LimbWidth::W32, 32),
            (LimbWidth::W64, 64),
        ] {
            assert_eq!(width.to_string(), bits.to_string());
        }
        assert_eq!(Bit::Zero.value(), 0);
        assert_eq!(Bit::One.value(), 1);
    }

    #[test]
    fn rejects_each_representable_out_of_range_operand_without_value_diagnostics() {
        let cases = [
            (LimbWidth::W4, 16u64),
            (LimbWidth::W8, 256u64),
            (LimbWidth::W32, u64::from(u32::MAX) + 1),
        ];
        for (width, first_invalid) in cases {
            assert_eq!(
                add_with_carry(width, first_invalid, 0, Bit::Zero),
                Err(LimbError::OperandOutOfRange {
                    operand: Operand::A,
                    width,
                })
            );
            assert_eq!(
                sub_with_borrow(width, 0, first_invalid, Bit::Zero),
                Err(LimbError::OperandOutOfRange {
                    operand: Operand::B,
                    width,
                })
            );
            let message = add_with_carry(width, first_invalid, 0, Bit::Zero)
                .expect_err("invalid left limb is rejected")
                .to_string();
            assert!(message.contains(&width.to_string()));
            assert!(message.contains("operand a"));
            assert!(!message.contains(&first_invalid.to_string()));
            let right_message = sub_with_borrow(width, 0, first_invalid, Bit::Zero)
                .expect_err("invalid right limb is rejected")
                .to_string();
            assert!(right_message.contains("operand b"));
        }
    }

    #[test]
    fn checks_a_before_b_when_both_operands_are_invalid() {
        assert_eq!(
            add_with_carry(LimbWidth::W4, 16, 16, Bit::Zero),
            Err(LimbError::OperandOutOfRange {
                operand: Operand::A,
                width: LimbWidth::W4,
            })
        );
    }

    #[test]
    fn width_64_accepts_every_u64_and_preserves_the_true_flags() {
        let maximum = u64::MAX;
        assert_eq!(
            add_with_carry(LimbWidth::W64, maximum, 0, Bit::Zero),
            Ok(super::AddResult {
                limb: maximum,
                carry_out: Bit::Zero,
            })
        );
        assert_eq!(
            add_with_carry(LimbWidth::W64, maximum, maximum, Bit::One),
            Ok(super::AddResult {
                limb: maximum,
                carry_out: Bit::One,
            })
        );
        assert_eq!(
            sub_with_borrow(LimbWidth::W64, 0, maximum, Bit::One),
            Ok(super::SubResult {
                limb: 0,
                borrow_out: Bit::One,
            })
        );
    }
}
