//! Canonical P-256 field elements and modular add/subtract.
//!
//! This module implements only the repository-owned F04a field contract.
//! Values use a private four-limb little-endian adapter, while the public byte
//! boundary is exactly 32-byte big-endian. It is not a point or scalar type.

#![forbid(unsafe_code)]

use core::cmp::Ordering;
use core::fmt;

use tls_limb_arithmetic::{add_with_carry, sub_with_borrow, Bit, LimbWidth};

const MODULUS: [u64; 4] = [
    0xffff_ffff_ffff_ffff,
    0x0000_0000_ffff_ffff,
    0,
    0xffff_ffff_0000_0001,
];

/// A canonical P-256 coordinate-field element with private little-endian limbs.
///
/// The private representation prevents callers from constructing values
/// outside `[0,p)`. It is not a curve point or P-256 scalar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct P256FieldElement {
    limbs: [u64; 4],
}

/// The two semantic rejection categories for strict field-integer decoding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum P256DecodeError {
    /// The input did not contain exactly 32 octets.
    WrongLength,
    /// The 32-byte big-endian integer was greater than or equal to `p`.
    NoncanonicalFieldInteger,
}

impl fmt::Display for P256DecodeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WrongLength => formatter.write_str("wrong_length"),
            Self::NoncanonicalFieldInteger => formatter.write_str("noncanonical_field_integer"),
        }
    }
}

impl std::error::Error for P256DecodeError {}

impl P256FieldElement {
    /// Decode exactly 32 big-endian bytes as a canonical P-256 field integer.
    ///
    /// Length is checked before the integer range. No reduction is performed.
    pub fn from_bytes(input: &[u8]) -> Result<Self, P256DecodeError> {
        if input.len() != 32 {
            return Err(P256DecodeError::WrongLength);
        }

        let mut limbs = [0u64; 4];
        for (index, limb) in limbs.iter_mut().enumerate() {
            let start = 24 - index * 8;
            let octets: [u8; 8] = input[start..start + 8]
                .try_into()
                .expect("validated field encoding contains four complete limbs");
            *limb = u64::from_be_bytes(octets);
        }

        if compare_limbs(&limbs, &MODULUS) != Ordering::Less {
            return Err(P256DecodeError::NoncanonicalFieldInteger);
        }
        Ok(Self { limbs })
    }

    /// Encode this canonical field element as exactly 32 big-endian bytes.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; 32] {
        let mut output = [0u8; 32];
        for (index, limb) in self.limbs.iter().enumerate() {
            let start = 24 - index * 8;
            output[start..start + 8].copy_from_slice(&limb.to_be_bytes());
        }
        output
    }

    /// Return the canonical sum in the P-256 coordinate field.
    #[must_use]
    pub fn add(&self, rhs: &Self) -> Self {
        let mut limbs = [0u64; 4];
        let mut carry = Bit::Zero;
        for (index, output) in limbs.iter_mut().enumerate() {
            let sum = add_with_carry(LimbWidth::W64, self.limbs[index], rhs.limbs[index], carry)
                .expect("every u64 is valid at width 64");
            *output = sum.limb;
            carry = sum.carry_out;
        }

        // The carry is the 257th bit, beyond limb 3, of the full sum. If
        // present, the low 256 bits are below p, so correction subtraction
        // borrows once and its wrapped low limbs are exactly (a+b)-p.
        if carry == Bit::One || compare_limbs(&limbs, &MODULUS) != Ordering::Less {
            let (corrected, correction_borrow) = subtract_modulus(&limbs);
            debug_assert_eq!(correction_borrow, carry);
            limbs = corrected;
        }
        Self { limbs }
    }

    /// Return the canonical difference in the P-256 coordinate field.
    #[must_use]
    pub fn sub(&self, rhs: &Self) -> Self {
        let mut limbs = [0u64; 4];
        let mut borrow = Bit::Zero;
        for (index, output) in limbs.iter_mut().enumerate() {
            let difference =
                sub_with_borrow(LimbWidth::W64, self.limbs[index], rhs.limbs[index], borrow)
                    .expect("every u64 is valid at width 64");
            *output = difference.limb;
            borrow = difference.borrow_out;
        }

        if borrow == Bit::One {
            // For a<b, the low difference is a-b+2^256. Adding p carries
            // beyond limb 3 and leaves a-b+p in the low four limbs.
            let (corrected, correction_carry) = add_modulus(&limbs);
            debug_assert_eq!(correction_carry, Bit::One);
            limbs = corrected;
        }
        Self { limbs }
    }
}

fn compare_limbs(left: &[u64; 4], right: &[u64; 4]) -> Ordering {
    for index in (0..4).rev() {
        match left[index].cmp(&right[index]) {
            Ordering::Equal => {}
            ordering => return ordering,
        }
    }
    Ordering::Equal
}

fn subtract_modulus(input: &[u64; 4]) -> ([u64; 4], Bit) {
    let mut output = [0u64; 4];
    let mut borrow = Bit::Zero;
    for (index, limb) in output.iter_mut().enumerate() {
        let difference = sub_with_borrow(LimbWidth::W64, input[index], MODULUS[index], borrow)
            .expect("every u64 is valid at width 64");
        *limb = difference.limb;
        borrow = difference.borrow_out;
    }
    (output, borrow)
}

fn add_modulus(input: &[u64; 4]) -> ([u64; 4], Bit) {
    let mut output = [0u64; 4];
    let mut carry = Bit::Zero;
    for (index, limb) in output.iter_mut().enumerate() {
        let sum = add_with_carry(LimbWidth::W64, input[index], MODULUS[index], carry)
            .expect("every u64 is valid at width 64");
        *limb = sum.limb;
        carry = sum.carry_out;
    }
    (output, carry)
}
