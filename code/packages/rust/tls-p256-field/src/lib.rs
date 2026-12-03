//! Canonical P-256 field elements and modular add/subtract/multiply.
//!
//! This module implements the repository-owned F04a and F04d field contracts.
//! Values use a private four-limb little-endian adapter, while the public byte
//! boundary is exactly 32-byte big-endian. It is not a point or scalar type.

#![forbid(unsafe_code)]

use core::cmp::Ordering;
use core::fmt;

use tls_limb_arithmetic::{add_with_carry, multiply_accumulate, sub_with_borrow, Bit, LimbWidth};

const INVERSE_EXPONENT: [u64; 4] = [
    0xffff_ffff_ffff_fffd,
    0x0000_0000_ffff_ffff,
    0,
    0xffff_ffff_0000_0001,
];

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

/// The semantic rejection category for inversion of zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum P256InverseError {
    /// Zero has no multiplicative inverse in the field.
    ZeroFieldElement,
}

impl fmt::Display for P256InverseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ZeroFieldElement => formatter.write_str("zero_field_element"),
        }
    }
}

impl std::error::Error for P256InverseError {}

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

    /// Return the canonical square in the P-256 coordinate field.
    #[must_use]
    pub fn square(&self) -> Self {
        self.mul(self)
    }

    /// Return the multiplicative inverse, rejecting zero.
    ///
    /// The fixed public exponent is evaluated by a 256-bit left-to-right
    /// square-and-multiply recurrence. This specifies functional behavior,
    /// not constant-time execution or suitability for secret data.
    pub fn inverse(&self) -> Result<Self, P256InverseError> {
        if self.limbs == [0; 4] {
            return Err(P256InverseError::ZeroFieldElement);
        }
        Ok(Self {
            limbs: pow_fixed(&self.limbs, &INVERSE_EXPONENT),
        })
    }

    /// Return the canonical product in the P-256 coordinate field.
    #[must_use]
    pub fn mul(&self, rhs: &Self) -> Self {
        let product = schoolbook_product(&self.limbs, &rhs.limbs);
        let limbs = reduce_product(&product);
        Self { limbs }
    }
}

/// Build the exact eight-limb product using four schoolbook rows.
///
/// Each cell is `a[i] * b[j] + t[i+j] + carry`. The limb package's MAC
/// helper returns the entire outgoing carry limb, which can be far larger
/// than one bit and is required by the next cell.
fn schoolbook_product(a: &[u64; 4], b: &[u64; 4]) -> [u64; 8] {
    let mut product = [0u64; 8];
    for (i, &a_limb) in a.iter().enumerate() {
        let mut carry = 0;
        for (j, &b_limb) in b.iter().enumerate() {
            let cell = multiply_accumulate(LimbWidth::W64, a_limb, b_limb, product[i + j], carry)
                .expect("canonical limbs and full-limb carries fit width 64");
            product[i + j] = cell.lo;
            carry = cell.carry_out;
        }

        // No earlier row reaches beyond i+3, so this final carry has a fresh
        // limb. Refuse to truncate or overwrite any unexpected contribution.
        assert_eq!(
            product[i + 4],
            0,
            "schoolbook row has an untouched carry limb"
        );
        product[i + 4] = carry;
    }
    product
}

/// Reduce the eight-limb product by p with the F04d fixed 512-step recurrence.
fn reduce_product(product: &[u64; 8]) -> [u64; 4] {
    let mut remainder = [0u64; 4];

    for bit_index in (0..512).rev() {
        let input_bit = (product[bit_index / 64] >> (bit_index % 64)) & 1;
        remainder = reducer_step(&remainder, input_bit).0;
    }

    debug_assert_eq!(compare_limbs(&remainder, &MODULUS), Ordering::Less);
    remainder
}

/// Process one bit of a binary long division, preserving the 257th bit.
fn reducer_step(remainder: &[u64; 4], bit: u64) -> ([u64; 4], bool) {
    debug_assert!(bit <= 1);
    debug_assert_eq!(compare_limbs(remainder, &MODULUS), Ordering::Less);

    let mut low = [0u64; 4];
    let mut shifted_bit = bit;
    for (index, &limb) in remainder.iter().enumerate() {
        low[index] = (limb << 1) | shifted_bit;
        shifted_bit = limb >> 63;
    }
    let top_bit = shifted_bit;

    // A nonzero top bit makes the 257-bit value greater than p even when its
    // low four limbs compare below p.
    let should_subtract = top_bit != 0 || compare_limbs(&low, &MODULUS) != Ordering::Less;

    if !should_subtract {
        assert_eq!(top_bit, 0, "a value below p fits four limbs");
        return (low, false);
    }

    let (result, borrow) = subtract_modulus(&low);

    // Account for subtraction borrow against the fifth input limb before
    // returning only the low four canonical result limbs.
    let high_after_subtract = top_bit
        .checked_sub(u64::from(borrow.value()))
        .expect("a reducer borrow is covered by the preserved top bit");
    assert_eq!(high_after_subtract, 0, "u-p is below p and fits four limbs");
    debug_assert_eq!(compare_limbs(&result, &MODULUS), Ordering::Less);
    (result, true)
}

fn pow_fixed(base: &[u64; 4], exponent: &[u64; 4]) -> [u64; 4] {
    let mut result = [1, 0, 0, 0];
    for bit_index in (0..256).rev() {
        let square = schoolbook_product(&result, &result);
        result = reduce_product(&square);
        if (exponent[bit_index / 64] >> (bit_index % 64)) & 1 == 1 {
            let product = schoolbook_product(&result, base);
            result = reduce_product(&product);
        }
    }
    result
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

#[cfg(test)]
#[path = "square_inverse_tests.rs"]
mod square_inverse_tests;

#[cfg(test)]
#[path = "multiplication_tests.rs"]
mod multiplication_tests;
